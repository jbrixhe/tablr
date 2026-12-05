//! Which emails a Restaurant gets about its Bookings, and where. Requests to
//! accept always go out: they need an answer. Managers choose the rest; the
//! Staff app shows it from M6.

use serde::{Deserialize, Serialize};
use tablr_platform::{actor::Actor, audit, db::Db};
use tablr_restaurants::SetupError;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotificationSettings {
    /// Where they go; `None` is the email address in the Restaurant Profile.
    pub email: Option<String>,
    /// A Guest booked.
    pub new_bookings: bool,
    /// A Guest changed their Booking.
    pub changes: bool,
    /// A Guest cancelled.
    pub cancellations: bool,
    /// Each morning, the day's Bookings.
    pub morning_summary: bool,
}

impl Default for NotificationSettings {
    fn default() -> Self {
        Self {
            email: None,
            new_bookings: true,
            changes: true,
            cancellations: true,
            morning_summary: true,
        }
    }
}

type Row = (Option<String>, bool, bool, bool, bool);

impl From<Row> for NotificationSettings {
    fn from((email, new_bookings, changes, cancellations, morning_summary): Row) -> Self {
        Self {
            email,
            new_bookings,
            changes,
            cancellations,
            morning_summary,
        }
    }
}

/// The Restaurant's choices; everything to its Profile's address until a
/// Manager changes them. Staff only.
pub async fn notification_settings(
    db: &Db,
    actor: &Actor,
) -> Result<NotificationSettings, SetupError> {
    if !actor.is_staff() {
        return Err(SetupError::Forbidden);
    }
    let mut tx = db.begin(actor).await?;
    let row: Option<Row> = sqlx::query_as(
        "SELECT email, new_bookings, changes, cancellations, morning_summary
         FROM notification_settings",
    )
    .fetch_optional(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(row.map(Into::into).unwrap_or_default())
}

/// Changes them. Where Guests' details are sent is a Sensitive Action: a
/// Manager who confirmed who they are, recorded in the Audit Log.
pub async fn set_notification_settings(
    db: &Db,
    actor: &Actor,
    settings: NotificationSettings,
) -> Result<NotificationSettings, SetupError> {
    if !actor.is_manager() {
        return Err(SetupError::Forbidden);
    }
    if !actor.confirmed {
        return Err(SetupError::NeedsConfirmation);
    }
    let email = match settings.email.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(raw) => Some(
            tablr_guests::email(raw)
                .map_err(|_| SetupError::Invalid(format!("{raw:?} is not an email address")))?,
        ),
    };
    let settings = NotificationSettings { email, ..settings };
    let mut tx = db.begin(actor).await?;
    sqlx::query(
        "INSERT INTO notification_settings
            (restaurant_id, email, new_bookings, changes, cancellations, morning_summary)
         VALUES (current_restaurant_id(), $1, $2, $3, $4, $5)
         ON CONFLICT (restaurant_id) DO UPDATE SET
            email = $1, new_bookings = $2, changes = $3, cancellations = $4,
            morning_summary = $5",
    )
    .bind(&settings.email)
    .bind(settings.new_bookings)
    .bind(settings.changes)
    .bind(settings.cancellations)
    .bind(settings.morning_summary)
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        actor,
        "notifications.changed",
        serde_json::json!({
            "own_address": settings.email.is_some(),
            "new_bookings": settings.new_bookings,
            "changes": settings.changes,
            "cancellations": settings.cancellations,
            "morning_summary": settings.morning_summary,
        }),
    )
    .await?;
    tx.commit().await?;
    Ok(settings)
}
