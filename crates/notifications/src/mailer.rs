//! Sending one email. In production through Brevo's SMTP relay, locally
//! through Mailcrab; tests use a fake that records what it was given.

use std::{future::Future, time::Duration};

use lettre::{
    AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor,
    message::{Mailbox, MultiPart},
};

/// An email ready to send, From the Restaurant's name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Email {
    pub from_name: String,
    pub to_address: String,
    pub to_name: Option<String>,
    /// The Restaurant's own address, so replies reach it.
    pub reply_to: Option<String>,
    pub subject: String,
    pub html: String,
    pub text: String,
}

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct MailError(pub String);

pub trait Mailer: Send + Sync {
    fn send(&self, email: &Email) -> impl Future<Output = Result<(), MailError>> + Send;
}

/// An SMTP server, e.g. `smtp://localhost:1025` (Mailcrab) or
/// `smtp://login:key@smtp-relay.brevo.com:587?tls=required` (Brevo), sending
/// from `from_address`.
pub struct Smtp {
    transport: AsyncSmtpTransport<Tokio1Executor>,
    from_address: lettre::Address,
}

impl Smtp {
    pub fn new(url: &str, from_address: &str) -> Result<Self, MailError> {
        let transport = AsyncSmtpTransport::<Tokio1Executor>::from_url(url)
            .map_err(|e| MailError(format!("the SMTP URL: {e}")))?
            .timeout(Some(Duration::from_secs(15)))
            .build();
        let from_address = from_address
            .parse()
            .map_err(|e| MailError(format!("the From address: {e}")))?;
        Ok(Self {
            transport,
            from_address,
        })
    }
}

impl Mailer for Smtp {
    async fn send(&self, email: &Email) -> Result<(), MailError> {
        let mut message = Message::builder()
            .from(Mailbox::new(
                Some(email.from_name.clone()),
                self.from_address.clone(),
            ))
            .to(Mailbox::new(
                email.to_name.clone(),
                email
                    .to_address
                    .parse()
                    .map_err(|e| MailError(format!("the recipient: {e}")))?,
            ))
            .subject(&email.subject);
        if let Some(reply_to) = &email.reply_to {
            message = message.reply_to(Mailbox::new(
                Some(email.from_name.clone()),
                reply_to
                    .parse()
                    .map_err(|e| MailError(format!("the Reply-To: {e}")))?,
            ));
        }
        let message = message
            .multipart(MultiPart::alternative_plain_html(
                email.text.clone(),
                email.html.clone(),
            ))
            .map_err(|e| MailError(e.to_string()))?;
        self.transport
            .send(message)
            .await
            .map(|_| ())
            .map_err(|e| MailError(e.to_string()))
    }
}
