//! Emails to Guests and Restaurants about Bookings: what happens to a Booking
//! goes to an outbox in the same transaction (`tablr_bookings::events`), and
//! the server turns it into emails and sends them ([`outbox`]).

mod guest;
mod layout;
pub mod mailer;
pub mod outbox;
mod restaurant;
pub mod settings;
mod words;
