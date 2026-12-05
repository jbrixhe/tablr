//! Booking rules: Booking Window, Minimum Notice, Approval Threshold, Change
//! Cutoff, the step between arrival times and the largest online party. The booking engine (M2) applies
//! them; Staff are not limited by the Booking Window or Minimum Notice.

use jiff::SignedDuration;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tablr_platform::audit;
use tablr_platform::{actor::Actor, db::Db};

use crate::SetupError;

/// Arrival times are offered every this many minutes; each divides an hour.
pub const ARRIVAL_INTERVALS: [i32; 6] = [5, 10, 15, 20, 30, 60];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, sqlx::FromRow)]
pub struct BookingRules {
    /// How many days ahead Guests may book online.
    pub booking_window_days: i32,
    /// How long before arrival Guests must book online, in minutes.
    pub minimum_notice_minutes: i32,
    /// Party Size from which a Booking starts as Pending; `None` is off. A
    /// party too large for any Table or Table Combination is Pending anyway.
    pub approval_threshold: Option<i32>,
    /// Minutes before a Seating after which Guests can no longer change or
    /// cancel themselves; `None` is off.
    pub change_cutoff_minutes: Option<i32>,
    /// Step between the arrival times offered, in minutes.
    pub arrival_interval_minutes: i32,
    /// The largest Party Size Guests may request online; larger groups are
    /// asked to call. Staff are not limited by it.
    pub largest_online_party: i32,
}

impl Default for BookingRules {
    fn default() -> Self {
        Self {
            booking_window_days: 90,
            minimum_notice_minutes: 60,
            approval_threshold: Some(8),
            change_cutoff_minutes: None,
            arrival_interval_minutes: 15,
            largest_online_party: 20,
        }
    }
}

impl BookingRules {
    pub fn validate(&self) -> Result<(), SetupError> {
        let invalid = |msg: &str| Err(SetupError::Invalid(msg.into()));
        if !(1..=730).contains(&self.booking_window_days) {
            return invalid("the Booking Window is 1 to 730 days");
        }
        if !(0..=10_080).contains(&self.minimum_notice_minutes) {
            return invalid("the Minimum Notice is 0 minutes to 7 days");
        }
        if self.approval_threshold.is_some_and(|t| t < 2) {
            return invalid("the Approval Threshold is 2 people or more");
        }
        if self
            .change_cutoff_minutes
            .is_some_and(|c| !(0..=10_080).contains(&c))
        {
            return invalid("the Change Cutoff is 0 minutes to 7 days");
        }
        if !ARRIVAL_INTERVALS.contains(&self.arrival_interval_minutes) {
            return invalid("arrival times are offered every 5, 10, 15, 20, 30 or 60 minutes");
        }
        if !(1..=500).contains(&self.largest_online_party) {
            return invalid("the largest online party is 1 to 500 people");
        }
        Ok(())
    }

    /// Whether a party that fits a Table or Table Combination needs Staff
    /// approval.
    pub fn needs_approval(&self, party_size: i32) -> bool {
        self.approval_threshold.is_some_and(|t| party_size >= t)
    }

    pub fn minimum_notice(&self) -> SignedDuration {
        SignedDuration::from_mins(i64::from(self.minimum_notice_minutes))
    }

    pub fn change_cutoff(&self) -> Option<SignedDuration> {
        self.change_cutoff_minutes
            .map(|m| SignedDuration::from_mins(i64::from(m)))
    }
}

/// The Restaurant's booking rules.
pub async fn booking_rules(db: &Db, actor: &Actor) -> Result<BookingRules, SetupError> {
    let mut tx = db.begin(actor).await?;
    let rules = load(&mut tx).await?;
    tx.commit().await?;
    Ok(rules)
}

/// The booking rules, within a transaction already isolated to the Restaurant.
pub async fn load(tx: &mut tablr_platform::db::Tx) -> Result<BookingRules, SetupError> {
    sqlx::query_as(
        "SELECT booking_window_days, minimum_notice_minutes, approval_threshold,
                change_cutoff_minutes, arrival_interval_minutes, largest_online_party
         FROM restaurants",
    )
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(SetupError::NotFound("Restaurant"))
}

/// Replaces the Restaurant's booking rules. Managers only.
pub async fn set_booking_rules(
    db: &Db,
    actor: &Actor,
    rules: BookingRules,
) -> Result<(), SetupError> {
    crate::require_sensitive(actor)?;
    rules.validate()?;
    let mut tx = db.begin(actor).await?;
    sqlx::query(
        "UPDATE restaurants SET booking_window_days = $1, minimum_notice_minutes = $2,
            approval_threshold = $3, change_cutoff_minutes = $4, arrival_interval_minutes = $5,
            largest_online_party = $6",
    )
    .bind(rules.booking_window_days)
    .bind(rules.minimum_notice_minutes)
    .bind(rules.approval_threshold)
    .bind(rules.change_cutoff_minutes)
    .bind(rules.arrival_interval_minutes)
    .bind(rules.largest_online_party)
    .execute(&mut *tx)
    .await?;
    audit::record(&mut tx, actor, "booking_rules.changed", json!(rules)).await?;
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_are_the_settled_ones() {
        let d = BookingRules::default();
        assert_eq!(d.booking_window_days, 90);
        assert_eq!(d.minimum_notice(), SignedDuration::from_hours(1));
        assert_eq!(d.approval_threshold, Some(8));
        assert_eq!(d.change_cutoff(), None);
        assert_eq!(d.arrival_interval_minutes, 15);
        assert_eq!(d.largest_online_party, 20);
        assert!(d.validate().is_ok());
    }

    #[test]
    fn parties_from_the_threshold_need_approval() {
        let d = BookingRules::default();
        assert!(!d.needs_approval(7));
        assert!(d.needs_approval(8));
        let off = BookingRules {
            approval_threshold: None,
            ..d
        };
        assert!(!off.needs_approval(20));
    }

    #[test]
    fn out_of_range_rules_are_refused() {
        let d = BookingRules::default();
        for bad in [
            BookingRules {
                booking_window_days: 0,
                ..d
            },
            BookingRules {
                minimum_notice_minutes: -1,
                ..d
            },
            BookingRules {
                approval_threshold: Some(1),
                ..d
            },
            BookingRules {
                change_cutoff_minutes: Some(20_000),
                ..d
            },
            BookingRules {
                arrival_interval_minutes: 25,
                ..d
            },
            BookingRules {
                largest_online_party: 0,
                ..d
            },
        ] {
            assert!(bad.validate().is_err(), "{bad:?}");
        }
    }
}
