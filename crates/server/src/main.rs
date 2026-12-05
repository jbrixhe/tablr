use std::time::Duration;

use tablr_identity::{
    accounts::RauthyAccounts,
    login::{Oidc, OidcConfig},
    sessions,
};
use tablr_platform::{actor::Privileged, db::Db};
use tablr_server::{
    auth::Auth,
    config::Config,
    http::{self, AppState},
    seed::{self, Seeded},
    telemetry,
};
use tokio::net::TcpListener;

#[tokio::main]
async fn main() -> std::process::ExitCode {
    match run().await {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("tablr-server: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let config = Config::from_env()?;
    telemetry::init(config.log_format);

    let db = Db::connect(config.database_url.expose()).await?;
    db.migrate().await?;
    tracing::info!("database ready");

    let accounts = match &config.rauthy_admin {
        Some(admin) => Some(RauthyAccounts::new(&admin.url, &admin.api_key)?),
        None => {
            tracing::warn!("TABLR_RAUTHY_URL is not set: invitations will not create accounts");
            None
        }
    };

    let args: Vec<String> = std::env::args().skip(2).collect();
    match std::env::args().nth(1).as_deref() {
        None | Some("serve") => {}
        Some("seed") => {
            match seed::seed(&db).await? {
                Seeded::Created(id) => println!("created {} ({id})", seed::DEMO_NAME),
                Seeded::AlreadyThere(id) => println!("{} already exists ({id})", seed::DEMO_NAME),
            }
            return Ok(());
        }
        Some("demo") => return tablr_server::demo::run(&db).await,
        Some("evening") => {
            return tablr_server::evening::run(&db, args.first().map(String::as_str)).await;
        }
        Some("agency") => {
            let [email, name] = &args[..] else {
                return Err("usage: tablr-server agency <email> <name>".into());
            };
            tablr_server::admin::agency(&db, accounts.as_ref(), email, name).await?;
            return Ok(());
        }
        Some("site-hook") => {
            let [restaurant, url] = &args[..] else {
                return Err(
                    "usage: tablr-server site-hook <restaurant id> <https://… deploy hook | off>"
                        .into(),
                );
            };
            let restaurant = tablr_platform::actor::RestaurantId(restaurant.parse()?);
            let url = (url != "off").then_some(url.as_str());
            if url
                .is_some_and(|u| !(u.starts_with("https://") || u.starts_with("http://localhost")))
            {
                return Err("the deploy hook must start with https://".into());
            }
            tablr_server::rebuild::set_hook(&db, restaurant, url).await?;
            println!(
                "{}",
                if url.is_some() {
                    "deploy hook set: the next change rebuilds the website"
                } else {
                    "deploy hook removed"
                }
            );
            return Ok(());
        }
        Some("invite") => {
            let (restaurant, email, name, role, language) = match &args[..] {
                [r, e, n, role] => (r, e, n, role, "fr"),
                [r, e, n, role, l] => (r, e, n, role, l.as_str()),
                _ => {
                    return Err("usage: tablr-server invite <restaurant id or name> <email> <name> <manager|staff> [fr|nl|en|de]".into());
                }
            };
            let invitation = tablr_identity::memberships::Invitation {
                email: email.clone(),
                name: name.clone(),
                language: language.into(),
                role: tablr_server::admin::role(role)?,
            };
            tablr_server::admin::invite_member(&db, accounts.as_ref(), restaurant, invitation)
                .await?;
            println!("invited {email} to {restaurant}");
            return Ok(());
        }
        Some("pair") => {
            let [restaurant, name] = &args[..] else {
                return Err(
                    "usage: tablr-server pair <restaurant id or name> <device name>".into(),
                );
            };
            let code = tablr_server::admin::pair_device(&db, restaurant, name).await?;
            println!(
                "On the tablet, open Tablr and enter {} (valid until {})",
                code.code, code.expires_at
            );
            return Ok(());
        }
        Some(other) => {
            return Err(format!(
                "unknown command {other:?}; use serve, seed, demo, evening, agency, invite or pair"
            )
            .into());
        }
    }

    tokio::spawn(end_overdue_bookings(db.clone()));
    tokio::spawn(purge_expired_sessions(db.clone()));
    tokio::spawn(forget_what_is_no_longer_needed(db.clone()));
    tokio::spawn(rebuild_websites(db.clone()));
    match &config.mail {
        Some(mail) => {
            let smtp = tablr_notifications::mailer::Smtp::new(&mail.smtp_url, &mail.from)?;
            let settings = tablr_notifications::outbox::Settings {
                public_url: config.public_url.clone(),
            };
            tokio::spawn(send_emails(db.clone(), settings, smtp));
        }
        None => tracing::warn!("TABLR_SMTP_URL is not set: emails wait until it is"),
    }

    let auth = match &config.oidc {
        Some(oidc) => Some(Auth {
            oidc: Oidc::new(OidcConfig {
                issuer: oidc.issuer.clone(),
                client_id: oidc.client_id.clone(),
                redirect_url: format!("{}/auth/callback", config.public_url),
            })?,
            secure_cookies: config.public_url.starts_with("https://"),
            origin: config.public_url.clone(),
        }),
        None => {
            tracing::warn!("TABLR_OIDC_ISSUER is not set: nobody can log in");
            None
        }
    };

    let turnstile = match &config.turnstile {
        Some(keys) => Some(tablr_server::public::BotCheck {
            site_key: keys.site_key.clone(),
            verifier: tablr_identity::turnstile::Turnstile::new(
                tablr_identity::turnstile::SITEVERIFY,
                &keys.secret,
            )?,
        }),
        None => {
            tracing::warn!(
                "TABLR_TURNSTILE_SITE_KEY is not set: every public Booking counts as an AI Assistant's"
            );
            None
        }
    };

    let listener = TcpListener::bind(config.listen_addr).await?;
    tracing::info!(addr = %config.listen_addr, "listening");

    axum::serve(
        listener,
        http::app(AppState {
            db,
            public_url: config.public_url.clone(),
            widget_dir: config.widget_dir.clone(),
            staff_dir: config.staff_dir.clone(),
            auth,
            accounts,
            turnstile,
        }),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await?;

    tracing::info!("stopped");
    Ok(())
}

/// Every few seconds, turns Booking events into emails and sends them.
async fn send_emails(
    db: Db,
    settings: tablr_notifications::outbox::Settings,
    smtp: tablr_notifications::mailer::Smtp,
) {
    use tablr_notifications::outbox::{prepare_due, send_due};
    let mut every = tokio::time::interval(Duration::from_secs(5));
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        every.tick().await;
        if let Err(error) = prepare_due(&db, &settings, jiff::Timestamp::now()).await {
            tracing::error!(%error, "could not prepare emails");
        }
        match send_due(&db, &smtp, jiff::Timestamp::now()).await {
            Ok(round) if round.sent + round.failed + round.given_up > 0 => {
                tracing::info!(
                    sent = round.sent,
                    failed = round.failed,
                    given_up = round.given_up,
                    "sent emails"
                );
            }
            Ok(_) => {}
            Err(error) => tracing::error!(%error, "could not send emails"),
        }
    }
}

/// Every minute, calls the deploy hooks of Restaurant websites whose content
/// changed and has settled.
async fn rebuild_websites(db: Db) {
    let http = match reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(15))
        .build()
    {
        Ok(http) => http,
        Err(error) => {
            tracing::error!(%error, "no HTTP client: websites will not be rebuilt");
            return;
        }
    };
    let mut every_minute = tokio::time::interval(Duration::from_secs(60));
    every_minute.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        every_minute.tick().await;
        if let Err(error) =
            tablr_server::rebuild::rebuild_due(&db, &http, jiff::Timestamp::now()).await
        {
            tracing::error!(%error, "could not rebuild websites");
        }
    }
}

/// Every minute, ends Unverified Bookings the Guest did not confirm and
/// Pending Bookings Staff did not answer, freeing their Tables.
async fn end_overdue_bookings(db: Db) {
    let job = Privileged::Job {
        name: "end overdue bookings",
    };
    let mut every_minute = tokio::time::interval(Duration::from_secs(60));
    every_minute.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        every_minute.tick().await;
        match tablr_bookings::lifecycle::expire_due(&db, &job, jiff::Timestamp::now()).await {
            Ok(ended) if ended.expired + ended.declined > 0 => {
                tracing::info!(
                    expired = ended.expired,
                    declined = ended.declined,
                    "ended overdue bookings"
                );
            }
            Ok(_) => {}
            Err(error) => tracing::error!(%error, "could not end overdue bookings"),
        }
    }
}

/// Every hour, deletes expired sessions, abandoned logins and unused
/// pairing codes.
async fn purge_expired_sessions(db: Db) {
    let mut every_hour = tokio::time::interval(Duration::from_secs(3600));
    every_hour.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        every_hour.tick().await;
        let now = jiff::Timestamp::now();
        if let Err(error) = sessions::purge_expired(&db, now).await {
            tracing::error!(%error, "could not purge expired sessions");
        }
        if let Err(error) = tablr_identity::devices::purge_expired_pairings(&db, now).await {
            tracing::error!(%error, "could not purge expired pairing codes");
        }
    }
}

/// Every hour, the privacy sweeps (M8): Booking notes and private links 30
/// days after the visit, lapsed Guests, sent emails after 30 days, Audit
/// Log entries after 12 months. Each is safe to run again.
async fn forget_what_is_no_longer_needed(db: Db) {
    let mut every_hour = tokio::time::interval(Duration::from_secs(3600));
    every_hour.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        every_hour.tick().await;
        let now = jiff::Timestamp::now();
        let report = |what: &str, done: Result<u64, String>| match done {
            Ok(0) => {}
            Ok(n) => tracing::info!(count = n, "privacy: {what}"),
            Err(error) => tracing::error!(%error, "privacy: could not {what}"),
        };
        use tablr_bookings::privacy;
        let e = |e: &dyn std::fmt::Display| e.to_string();
        report(
            "erase old booking notes",
            privacy::erase_old_notes(&db, now).await.map_err(|x| e(&x)),
        );
        report(
            "anonymise lapsed guests",
            privacy::anonymise_lapsed(&db, now).await.map_err(|x| e(&x)),
        );
        report(
            "forget sent emails",
            tablr_notifications::outbox::forget_sent(&db, now)
                .await
                .map_err(|x| e(&x)),
        );
        report(
            "forget old audit log entries",
            tablr_platform::audit::forget_old(&db, now)
                .await
                .map_err(|x| e(&x)),
        );
    }
}

/// Resolves on Ctrl-C or SIGTERM, so in-flight requests finish before exit.
async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c().await.ok();
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {}
        () = terminate => {}
    }
}
