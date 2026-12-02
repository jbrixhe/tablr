# Guest records are kept per Restaurant and never shared

Each Restaurant has its own Guests (visit history, No-shows, notes), matched by email and phone within that Restaurant only. Even when the same person books at several of our client Restaurants, or one owner runs several Restaurants, nothing about a Guest is shared between them. Under GDPR each Restaurant is the data controller for its own Guests and the Agency is only their processor; sharing Guest data across unrelated businesses would need a legal basis and consent we don't have. A shared, platform-wide Guest identity would be simpler for cross-Restaurant features, but it is the riskier default and hard to untangle later.

## Consequences

- Restaurant groups (shared Guests across an owner's Restaurants) are not supported; adding them later needs its own consent model.
- Guests without a Booking for 24 months (configurable) are anonymised, and Booking notes are erased 30 days after the visit, since they often contain health information.
