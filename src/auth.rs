use axum::{extract::State,http::{header::AUTHORIZATION,HeaderMap,StatusCode},response::{IntoResponse,Response},routing::{get,post},Json,Router};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD,Engine as _};
use rand::{rngs::OsRng,RngCore};
use serde::{Deserialize,Serialize};
use sha2::{Digest,Sha256};
use sqlx::{postgres::PgPoolOptions,PgPool};
use std::{env,net::SocketAddr,time::Duration};
use tokio::net::TcpListener;

#[derive(Clone)] struct AuthState { db: PgPool }
#[derive(Deserialize)] struct Credentials { email: String, password: String }
#[derive(Serialize)] struct Account { id: i64, email: String }
#[derive(Serialize)] struct AuthResponse { account: Account, access_token: String, token_type: &'static str }
#[derive(Serialize)] struct ErrorBody { error: &'static str, message: String }

enum AuthError { InvalidInput(&'static str), Unauthorized, Conflict, Internal }
impl IntoResponse for AuthError {
    fn into_response(self) -> Response {
        let (status, code, message) = match self {
            Self::InvalidInput(m) => (StatusCode::BAD_REQUEST,"invalid_input",m.to_owned()),
            Self::Unauthorized => (StatusCode::UNAUTHORIZED,"unauthorized","Invalid email or password".to_owned()),
            Self::Conflict => (StatusCode::CONFLICT,"account_exists","An account with this email already exists".to_owned()),
            Self::Internal => (StatusCode::INTERNAL_SERVER_ERROR,"internal_error","The request could not be completed".to_owned()),
        };
        (status,Json(ErrorBody{error:code,message})).into_response()
    }
}
fn validate(input:&Credentials)->Result<(),AuthError>{
    let email=input.email.trim();
    if email.is_empty() || email.len()>320 || !email.contains('@') { return Err(AuthError::InvalidInput("A valid email address is required")); }
    if input.password.len()<12 || input.password.len()>1024 { return Err(AuthError::InvalidInput("Password must be between 12 and 1024 bytes")); }
    Ok(())
}
fn token_hash(token:&str)->Vec<u8>{ Sha256::digest(token.as_bytes()).to_vec() }
fn new_token()->String{ let mut bytes=[0_u8;32]; OsRng.fill_bytes(&mut bytes); URL_SAFE_NO_PAD.encode(bytes) }
async fn create_session(db:&PgPool,user_id:i64)->Result<String,AuthError>{
    let token=new_token();
    sqlx::query("INSERT INTO auth_sessions (user_id,token_hash,expires_at) VALUES ($1,$2,now()+interval '30 days')")
        .bind(user_id).bind(token_hash(&token)).execute(db).await.map_err(|_|AuthError::Internal)?;
    Ok(token)
}
async fn register(State(state):State<AuthState>,Json(input):Json<Credentials>)->Result<impl IntoResponse,AuthError>{
    validate(&input)?;
    let email=input.email.trim().to_ascii_lowercase();
    let password=input.password;
    let password_hash=tokio::task::spawn_blocking(move||{
        use argon2::{password_hash::SaltString,Argon2,PasswordHasher};
        let salt=SaltString::generate(&mut OsRng);
        Argon2::default().hash_password(password.as_bytes(),&salt).map(|h|h.to_string()).map_err(|_|())
    }).await.map_err(|_|AuthError::Internal)?.map_err(|_|AuthError::Internal)?;
    let result=sqlx::query_scalar::<_,i64>("INSERT INTO users(email,password_hash) VALUES($1,$2) RETURNING id")
        .bind(email.clone()).bind(password_hash).fetch_one(&state.db).await;
    let user_id=match result{
        Ok(id)=>id,
        Err(sqlx::Error::Database(e)) if e.code().as_deref()==Some("23505")=>return Err(AuthError::Conflict),
        Err(_)=>return Err(AuthError::Internal),
    };
    let token=create_session(&state.db,user_id).await?;
    Ok((StatusCode::CREATED,Json(AuthResponse{account:Account{id:user_id,email},access_token:token,token_type:"Bearer"})))
}
async fn login(State(state):State<AuthState>,Json(input):Json<Credentials>)->Result<Json<AuthResponse>,AuthError>{
    if input.email.trim().is_empty()||input.password.is_empty(){return Err(AuthError::Unauthorized);}
    let row=sqlx::query_as::<_,(i64,String,String)>("SELECT id,email,password_hash FROM users WHERE email=$1")
        .bind(input.email.trim().to_ascii_lowercase()).fetch_optional(&state.db).await.map_err(|_|AuthError::Internal)?.ok_or(AuthError::Unauthorized)?;
    let password=input.password;
    let stored=row.2;
    let valid=tokio::task::spawn_blocking(move||{
        use argon2::{password_hash::PasswordHash,Argon2,PasswordVerifier};
        PasswordHash::new(&stored).map(|p|Argon2::default().verify_password(password.as_bytes(),&p).is_ok()).unwrap_or(false)
    }).await.map_err(|_|AuthError::Internal)?;
    if !valid{return Err(AuthError::Unauthorized);}
    let token=create_session(&state.db,row.0).await?;
    Ok(Json(AuthResponse{account:Account{id:row.0,email:row.1},access_token:token,token_type:"Bearer"}))
}
fn bearer(headers:&HeaderMap)->Result<String,AuthError>{
    let value=headers.get(AUTHORIZATION).and_then(|v|v.to_str().ok()).ok_or(AuthError::Unauthorized)?;
    let token=value.strip_prefix("Bearer ").ok_or(AuthError::Unauthorized)?;
    if token.len()<32||token.len()>128{return Err(AuthError::Unauthorized);}
    Ok(token.to_owned())
}
async fn me(State(state):State<AuthState>,headers:HeaderMap)->Result<Json<Account>,AuthError>{
    let token=bearer(&headers)?;
    let row=sqlx::query_as::<_,(i64,String)>("SELECT users.id,users.email FROM auth_sessions JOIN users ON users.id=auth_sessions.user_id WHERE auth_sessions.token_hash=$1 AND auth_sessions.expires_at>now()")
        .bind(token_hash(&token)).fetch_optional(&state.db).await.map_err(|_|AuthError::Internal)?.ok_or(AuthError::Unauthorized)?;
    Ok(Json(Account{id:row.0,email:row.1}))
}
async fn logout(State(state):State<AuthState>,headers:HeaderMap)->Result<StatusCode,AuthError>{
    let token=bearer(&headers)?;
    let result=sqlx::query("DELETE FROM auth_sessions WHERE token_hash=$1").bind(token_hash(&token)).execute(&state.db).await.map_err(|_|AuthError::Internal)?;
    if result.rows_affected()==0{return Err(AuthError::Unauthorized);}
    Ok(StatusCode::NO_CONTENT)
}
async fn health()->&'static str{"ok"}
pub async fn serve()->anyhow::Result<()>{
    let url=env::var("DATABASE_URL").map_err(|_|anyhow::anyhow!("DATABASE_URL is required"))?;
    let address:SocketAddr=env::var("VONK_AUTH_ADDR").unwrap_or_else(|_|"127.0.0.1:4318".into()).parse()?;
    let db=PgPoolOptions::new().max_connections(10).acquire_timeout(Duration::from_secs(5)).connect(&url).await?;
    sqlx::migrate!("./migrations").run(&db).await?;
    let app=Router::new().route("/health",get(health)).route("/v1/auth/register",post(register))
        .route("/v1/auth/login",post(login)).route("/v1/auth/me",get(me)).route("/v1/auth/logout",post(logout))
        .with_state(AuthState{db});
    let listener=TcpListener::bind(address).await?;
    println!("Vonk account API listening on http://{address}");
    axum::serve(listener,app).await?;
    Ok(())
}
