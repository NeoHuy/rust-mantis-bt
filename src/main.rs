use std::net::SocketAddr;
use std::time::Duration;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let db_path = std::env::var("MANTIS_DB_PATH").unwrap_or_else(|_| "mantis.db".to_string());
    let db = rust_mantis_bt::db::Db::open(&db_path)?;

    if let Some(msg) = rust_mantis_bt::handle_cli_command(&db, &args)? {
        println!("{}", msg);
        return Ok(());
    }

    // Start background email dispatcher worker if SMTP or SendGrid is configured
    if let Some(dispatcher) = rust_mantis_bt::mailer::MailDispatcher::from_env() {
        println!(
            "{} initialized. Starting background worker (15s interval)...",
            dispatcher.description()
        );
        let worker_db = db.clone();
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(15));
            loop {
                interval.tick().await;
                if let Err(e) = dispatcher.dispatch_pending_queue(&worker_db).await {
                    eprintln!("[email-worker] Error dispatching email queue: {}", e);
                }
            }
        });
    } else {
        println!(
            "No SMTP or SendGrid transport configured; email background worker will not start."
        );
    }

    let addr_str = std::env::var("MANTIS_ADDR")
        .unwrap_or_else(|_| rust_mantis_bt::DEFAULT_MANTIS_ADDR.to_string());
    println!("Base URL for issue notifications: {}", db.base_url());

    let app = rust_mantis_bt::build_router(db);

    let addr: SocketAddr = addr_str.parse()?;
    println!("Starting MantisBT on http://{}", addr);
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}
