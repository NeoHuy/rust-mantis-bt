use crate::db::Db;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmailAddress {
    pub email: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Personalization {
    pub to: Vec<EmailAddress>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Sender {
    pub email: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Content {
    #[serde(rename = "type")]
    pub content_type: String,
    pub value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SendGridPayload {
    pub personalizations: Vec<Personalization>,
    pub from: Sender,
    pub subject: String,
    pub content: Vec<Content>,
}

impl SendGridPayload {
    pub fn new(
        to_email: &str,
        from_email: &str,
        from_name: &str,
        subject: &str,
        body: &str,
    ) -> Self {
        Self {
            personalizations: vec![Personalization {
                to: vec![EmailAddress {
                    email: to_email.trim().to_string(),
                }],
            }],
            from: Sender {
                email: from_email.trim().to_string(),
                name: from_name.trim().to_string(),
            },
            subject: subject.to_string(),
            content: vec![Content {
                content_type: "text/plain".to_string(),
                value: body.to_string(),
            }],
        }
    }
}

#[derive(Clone, Debug)]
pub struct SendGridMailer {
    client: reqwest::Client,
    pub api_key: String,
    pub from_email: String,
    pub from_name: String,
    pub endpoint: String,
}

impl SendGridMailer {
    pub fn new(api_key: String, from_email: String, from_name: String) -> Self {
        Self {
            client: reqwest::Client::new(),
            api_key,
            from_email,
            from_name,
            endpoint: "https://api.sendgrid.com/v3/mail/send".to_string(),
        }
    }

    pub fn from_env() -> Option<Self> {
        let api_key = std::env::var("SENDGRID_API_KEY").ok()?.trim().to_string();
        if api_key.is_empty() {
            return None;
        }
        let from_email = std::env::var("SENDGRID_FROM_EMAIL")
            .unwrap_or_else(|_| "no-reply@example.com".to_string());
        let from_name = std::env::var("SENDGRID_FROM_NAME")
            .unwrap_or_else(|_| "Mantis Bug Tracker".to_string());
        let mut mailer = Self::new(api_key, from_email, from_name);
        if let Ok(endpoint) = std::env::var("SENDGRID_ENDPOINT") {
            if !endpoint.trim().is_empty() {
                mailer.endpoint = endpoint.trim().to_string();
            }
        }
        Some(mailer)
    }

    pub fn with_endpoint(mut self, endpoint: String) -> Self {
        self.endpoint = endpoint;
        self
    }

    pub async fn send(&self, to_email: &str, subject: &str, body: &str) -> Result<(), String> {
        let payload =
            SendGridPayload::new(to_email, &self.from_email, &self.from_name, subject, body);

        let res = self
            .client
            .post(&self.endpoint)
            .bearer_auth(&self.api_key)
            .json(&payload)
            .send()
            .await
            .map_err(|e| format!("Failed to send request to SendGrid: {}", e))?;

        let status = res.status();
        if status.is_success() {
            Ok(())
        } else {
            let error_text = res
                .text()
                .await
                .unwrap_or_else(|_| "<failed to read response text>".to_string());
            Err(format!(
                "SendGrid API returned status {}: {}",
                status, error_text
            ))
        }
    }

    pub async fn dispatch_pending_queue(&self, db: &Db) -> Result<usize, String> {
        let emails = db
            .list_queued_emails()
            .map_err(|e| format!("Database query error: {}", e))?;

        let mut sent_count = 0;
        for item in emails {
            match self.send(&item.email, &item.subject, &item.body).await {
                Ok(_) => {
                    if let Err(e) = db.delete_queued_email(item.email_id) {
                        eprintln!(
                            "[mailer] Failed to remove sent email ID {} from queue: {}",
                            item.email_id, e
                        );
                    }
                    sent_count += 1;
                }
                Err(e) => {
                    eprintln!(
                        "[mailer] Failed to send email ID {} to {}: {}",
                        item.email_id, item.email, e
                    );
                }
            }
        }
        Ok(sent_count)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmtpTlsMode {
    StartTls,
    Tls,
    None,
}

impl SmtpTlsMode {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "tls" | "smtps" | "ssl" => Self::Tls,
            "none" | "plain" => Self::None,
            _ => Self::StartTls,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SmtpConfig {
    pub host: String,
    pub port: u16,
    pub username: Option<String>,
    pub password: Option<String>,
    pub tls_mode: SmtpTlsMode,
    pub from_email: String,
    pub from_name: String,
}

impl SmtpConfig {
    pub fn from_env() -> Option<Self> {
        let host = std::env::var("MANTIS_SMTP_HOST").ok()?.trim().to_string();
        if host.is_empty() {
            return None;
        }
        let tls_mode = std::env::var("MANTIS_SMTP_TLS")
            .map(|s| SmtpTlsMode::parse(&s))
            .unwrap_or(SmtpTlsMode::StartTls);
        let default_port = match tls_mode {
            SmtpTlsMode::Tls => 465,
            SmtpTlsMode::StartTls => 587,
            SmtpTlsMode::None => 25,
        };
        let port = std::env::var("MANTIS_SMTP_PORT")
            .ok()
            .and_then(|s| s.trim().parse::<u16>().ok())
            .unwrap_or(default_port);
        let username = std::env::var("MANTIS_SMTP_USERNAME")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        let password = std::env::var("MANTIS_SMTP_PASSWORD")
            .ok()
            .filter(|s| !s.is_empty());
        let from_email = std::env::var("MANTIS_SMTP_FROM_EMAIL")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                std::env::var("SENDGRID_FROM_EMAIL")
                    .ok()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
            })
            .unwrap_or_else(|| "no-reply@example.com".to_string());
        let from_name = std::env::var("MANTIS_SMTP_FROM_NAME")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .or_else(|| {
                std::env::var("SENDGRID_FROM_NAME")
                    .ok()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
            })
            .unwrap_or_else(|| "Mantis Bug Tracker".to_string());

        Some(Self {
            host,
            port,
            username,
            password,
            tls_mode,
            from_email,
            from_name,
        })
    }
}

#[derive(Clone, Debug)]
pub struct SmtpMailer {
    pub config: SmtpConfig,
}

impl SmtpMailer {
    pub fn new(config: SmtpConfig) -> Self {
        Self { config }
    }

    pub fn from_env() -> Option<Self> {
        SmtpConfig::from_env().map(Self::new)
    }

    pub fn build_message(
        &self,
        to_email: &str,
        subject: &str,
        body: &str,
    ) -> Result<lettre::Message, String> {
        let from_addr: lettre::message::Mailbox =
            if self.config.from_name.trim().is_empty() {
                self.config.from_email.trim().parse().map_err(|e| {
                    format!("Invalid sender email '{}': {}", self.config.from_email, e)
                })?
            } else {
                let addr: lettre::Address = self.config.from_email.trim().parse().map_err(|e| {
                    format!("Invalid sender email '{}': {}", self.config.from_email, e)
                })?;
                lettre::message::Mailbox::new(Some(self.config.from_name.clone()), addr)
            };
        let to_addr: lettre::message::Mailbox = to_email
            .trim()
            .parse()
            .map_err(|e| format!("Invalid recipient email '{}': {}", to_email, e))?;

        lettre::Message::builder()
            .from(from_addr)
            .to(to_addr)
            .subject(subject)
            .header(lettre::message::header::ContentType::TEXT_PLAIN)
            .body(body.to_string())
            .map_err(|e| format!("Failed to build SMTP message: {}", e))
    }

    fn build_transport(
        &self,
    ) -> Result<lettre::AsyncSmtpTransport<lettre::Tokio1Executor>, String> {
        use lettre::transport::smtp::authentication::Credentials;
        use lettre::{AsyncSmtpTransport, Tokio1Executor};

        if self.config.tls_mode == SmtpTlsMode::None
            && (self.config.username.is_some() || self.config.password.is_some())
        {
            eprintln!(
                "[mailer] WARNING: SMTP credentials are configured with MANTIS_SMTP_TLS=none (unencrypted AUTH)."
            );
        }

        let mut builder = match self.config.tls_mode {
            SmtpTlsMode::StartTls => {
                AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&self.config.host)
                    .map_err(|e| format!("Failed to initialize SMTP STARTTLS transport: {}", e))?
            }
            SmtpTlsMode::Tls => AsyncSmtpTransport::<Tokio1Executor>::relay(&self.config.host)
                .map_err(|e| format!("Failed to initialize SMTP TLS transport: {}", e))?,
            SmtpTlsMode::None => {
                AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&self.config.host)
            }
        };
        builder = builder.port(self.config.port);

        if let (Some(u), Some(p)) = (&self.config.username, &self.config.password) {
            builder = builder.credentials(Credentials::new(u.clone(), p.clone()));
        }

        Ok(builder.build())
    }

    pub async fn send(&self, to_email: &str, subject: &str, body: &str) -> Result<(), String> {
        use lettre::AsyncTransport;

        let msg = self.build_message(to_email, subject, body)?;
        let transport = self.build_transport()?;
        transport
            .send(msg)
            .await
            .map(|_| ())
            .map_err(|e| format!("SMTP send failed: {}", e))
    }

    pub async fn dispatch_pending_queue(&self, db: &Db) -> Result<usize, String> {
        use lettre::AsyncTransport;

        let emails = db
            .list_queued_emails()
            .map_err(|e| format!("Database query error: {}", e))?;
        if emails.is_empty() {
            return Ok(0);
        }

        let transport = self.build_transport()?;
        let mut sent_count = 0;
        for item in emails {
            let msg = match self.build_message(&item.email, &item.subject, &item.body) {
                Ok(m) => m,
                Err(e) => {
                    eprintln!(
                        "[mailer] Dropping permanently invalid SMTP email ID {} ({}): {}",
                        item.email_id, item.email, e
                    );
                    let _ = db.delete_queued_email(item.email_id);
                    continue;
                }
            };
            match transport.send(msg).await {
                Ok(_) => {
                    if let Err(e) = db.delete_queued_email(item.email_id) {
                        eprintln!(
                            "[mailer] Failed to remove sent email ID {} from queue: {}",
                            item.email_id, e
                        );
                    }
                    sent_count += 1;
                }
                Err(e) => {
                    eprintln!(
                        "[mailer] Failed to send SMTP email ID {} to {}: {}",
                        item.email_id, item.email, e
                    );
                }
            }
        }
        Ok(sent_count)
    }
}

#[derive(Clone, Debug)]
pub enum MailDispatcher {
    Smtp(SmtpMailer),
    SendGrid(SendGridMailer),
}

impl MailDispatcher {
    pub fn from_env() -> Option<Self> {
        let driver = std::env::var("MANTIS_MAIL_DRIVER")
            .unwrap_or_else(|_| "auto".to_string())
            .trim()
            .to_ascii_lowercase();
        match driver.as_str() {
            "smtp" => SmtpMailer::from_env().map(Self::Smtp),
            "sendgrid" => SendGridMailer::from_env().map(Self::SendGrid),
            _ => SmtpMailer::from_env()
                .map(Self::Smtp)
                .or_else(|| SendGridMailer::from_env().map(Self::SendGrid)),
        }
    }

    pub fn driver_name(&self) -> &'static str {
        match self {
            Self::Smtp(_) => "SMTP",
            Self::SendGrid(_) => "SendGrid",
        }
    }

    pub fn description(&self) -> String {
        match self {
            Self::Smtp(s) => format!(
                "SMTP ({}:{}, {:?}, from: {} <{}>)",
                s.config.host,
                s.config.port,
                s.config.tls_mode,
                s.config.from_name,
                s.config.from_email
            ),
            Self::SendGrid(sg) => format!("SendGrid (from: {} <{}>)", sg.from_name, sg.from_email),
        }
    }

    pub async fn send(&self, to_email: &str, subject: &str, body: &str) -> Result<(), String> {
        match self {
            Self::Smtp(s) => s.send(to_email, subject, body).await,
            Self::SendGrid(sg) => sg.send(to_email, subject, body).await,
        }
    }

    pub async fn dispatch_pending_queue(&self, db: &Db) -> Result<usize, String> {
        match self {
            Self::Smtp(s) => s.dispatch_pending_queue(db).await,
            Self::SendGrid(sg) => sg.dispatch_pending_queue(db).await,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_smtp_tls_mode_parse_and_message_builder() {
        assert_eq!(SmtpTlsMode::parse("starttls"), SmtpTlsMode::StartTls);
        assert_eq!(SmtpTlsMode::parse("TLS"), SmtpTlsMode::Tls);
        assert_eq!(SmtpTlsMode::parse("smtps"), SmtpTlsMode::Tls);
        assert_eq!(SmtpTlsMode::parse("none"), SmtpTlsMode::None);

        let cfg = SmtpConfig {
            host: "127.0.0.1".to_string(),
            port: 2525,
            username: None,
            password: None,
            tls_mode: SmtpTlsMode::None,
            from_email: "noreply@mantis.local".to_string(),
            from_name: "MantisBT".to_string(),
        };
        let mailer = SmtpMailer::new(cfg);
        let msg = mailer
            .build_message("user@example.com", "Test Subject", "Hello SMTP")
            .unwrap();
        let formatted = String::from_utf8_lossy(&msg.formatted()).to_string();
        assert!(formatted.contains("Test Subject"));
        assert!(formatted.contains("user@example.com"));
        assert!(formatted.contains("Hello SMTP"));
    }
}
