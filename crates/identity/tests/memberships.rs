//! Memberships and the Audit Log, through the database.

use sqlx::PgPool;
use tablr_identity::{
    IdentityError,
    audit::{By, audit_log},
    memberships::{Invitation, invite, members, memberships_of, remove, set_role},
};
use tablr_platform::{
    actor::{Actor, PersonId, Privileged, RestaurantId, Role, Who},
    db::Db,
};
use tablr_restaurants::layout::{NewRestaurant, create_restaurant};

struct Setup {
    db: Db,
    pool: PgPool,
    agency: PersonId,
}

async fn setup(pool: PgPool) -> Setup {
    let agency = PersonId::new();
    sqlx::query("INSERT INTO people (id, email, name, agency) VALUES ($1, 'agency@tablr.test', 'Agence', true)")
        .bind(agency)
        .execute(&pool)
        .await
        .unwrap();
    Setup {
        db: Db::from_pool(pool.clone()),
        pool,
        agency,
    }
}

impl Setup {
    async fn restaurant(&self, name: &str) -> RestaurantId {
        create_restaurant(
            &self.db,
            &Privileged::Agency {
                person: self.agency,
            },
            NewRestaurant {
                name: name.into(),
                time_zone: None,
                languages: None,
            },
        )
        .await
        .unwrap()
        .id
    }

    fn agency_in(&self, restaurant: RestaurantId) -> Actor {
        Actor {
            restaurant,
            who: Who::Agency {
                person: self.agency,
            },
            confirmed: true,
        }
    }
}

fn member(restaurant: RestaurantId, person: PersonId, role: Role) -> Actor {
    Actor {
        restaurant,
        who: Who::Member { person, role },
        confirmed: true,
    }
}

fn invitation(email: &str, name: &str, role: Role) -> Invitation {
    Invitation {
        email: email.into(),
        name: name.into(),
        language: "fr".into(),
        role,
    }
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn the_agency_invites_a_manager_who_invites_staff(pool: PgPool) {
    let s = setup(pool).await;
    let r = s.restaurant("Chez Marie").await;
    let marie = invite(
        &s.db,
        &s.agency_in(r),
        invitation(" Marie@ChezMarie.be ", "Marie", Role::Manager),
    )
    .await
    .unwrap();
    let manager = member(r, marie, Role::Manager);
    let paul = invite(
        &s.db,
        &manager,
        invitation("paul@chezmarie.be", "Paul", Role::Staff),
    )
    .await
    .unwrap();

    let list = members(&s.db, &manager).await.unwrap();
    let names: Vec<(&str, &str, Role)> = list
        .iter()
        .map(|m| (m.name.as_str(), m.email.as_str(), m.role))
        .collect();
    assert_eq!(
        names,
        [
            ("Marie", "marie@chezmarie.be", Role::Manager),
            ("Paul", "paul@chezmarie.be", Role::Staff)
        ]
    );
    assert!(list.iter().all(|m| m.joined_at.is_none()));

    let log = audit_log(&s.db, &manager, None, 50).await.unwrap();
    let steps: Vec<(&str, &By)> = log.iter().map(|e| (e.action.as_str(), &e.by)).collect();
    assert_eq!(
        steps,
        [
            (
                "membership.invited",
                &By::Member {
                    person: marie,
                    name: Some("Marie".into())
                }
            ),
            ("membership.invited", &By::Agency { person: s.agency }),
        ]
    );
    assert_eq!(log[0].details["person"], paul.0.to_string());
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn one_person_in_two_restaurants_each_seeing_only_its_own(pool: PgPool) {
    let s = setup(pool).await;
    let a = s.restaurant("Chez Marie").await;
    let b = s.restaurant("Le Bistrot").await;
    let marie = invite(
        &s.db,
        &s.agency_in(a),
        invitation("marie@x.be", "Marie", Role::Manager),
    )
    .await
    .unwrap();
    let paul = invite(
        &s.db,
        &s.agency_in(b),
        invitation("paul@x.be", "Paul", Role::Manager),
    )
    .await
    .unwrap();
    // Le Bistrot invites Marie under another name: she stays "Marie".
    let again = invite(
        &s.db,
        &member(b, paul, Role::Manager),
        invitation("MARIE@x.be", "Mme Dupont", Role::Staff),
    )
    .await
    .unwrap();
    assert_eq!(again, marie);
    let at_b = members(&s.db, &member(b, paul, Role::Manager))
        .await
        .unwrap();
    assert_eq!(
        at_b.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(),
        ["Marie", "Paul"]
    );
    let at_a = members(&s.db, &member(a, marie, Role::Manager))
        .await
        .unwrap();
    assert_eq!(
        at_a.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(),
        ["Marie"]
    );

    // Inside Chez Marie, Paul does not exist.
    let mut tx = s.db.begin(&member(a, marie, Role::Manager)).await.unwrap();
    let seen: i64 = sqlx::query_scalar("SELECT count(*) FROM people")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(seen, 1);

    let of_marie = memberships_of(&s.db, marie).await.unwrap();
    let roles: Vec<(&str, Role)> = of_marie
        .iter()
        .map(|m| (m.restaurant_name.as_str(), m.role))
        .collect();
    assert_eq!(
        roles,
        [("Chez Marie", Role::Manager), ("Le Bistrot", Role::Staff)]
    );
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn a_restaurant_keeps_a_manager(pool: PgPool) {
    let s = setup(pool).await;
    let r = s.restaurant("Chez Marie").await;
    let marie = invite(
        &s.db,
        &s.agency_in(r),
        invitation("marie@x.be", "Marie", Role::Manager),
    )
    .await
    .unwrap();
    let me = member(r, marie, Role::Manager);
    assert!(matches!(
        set_role(&s.db, &me, marie, Role::Staff).await,
        Err(IdentityError::LastManager)
    ));
    assert!(matches!(
        remove(&s.db, &me, marie).await,
        Err(IdentityError::LastManager)
    ));
    let luc = invite(&s.db, &me, invitation("luc@x.be", "Luc", Role::Staff))
        .await
        .unwrap();
    set_role(&s.db, &me, luc, Role::Manager).await.unwrap();
    remove(&s.db, &me, marie).await.unwrap();
    let left = members(&s.db, &member(r, luc, Role::Manager))
        .await
        .unwrap();
    assert_eq!(left.len(), 1);

    let log = audit_log(&s.db, &member(r, luc, Role::Manager), None, 50)
        .await
        .unwrap();
    let actions: Vec<&str> = log.iter().map(|e| e.action.as_str()).collect();
    assert_eq!(
        actions,
        [
            "membership.removed",
            "membership.role_changed",
            "membership.invited",
            "membership.invited"
        ]
    );
    // Marie has left: her entries no longer show her name.
    assert_eq!(
        log[0].by,
        By::Member {
            person: marie,
            name: None
        }
    );
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn staff_cannot_manage_members_or_read_the_audit_log(pool: PgPool) {
    let s = setup(pool).await;
    let r = s.restaurant("Chez Marie").await;
    let paul = invite(
        &s.db,
        &s.agency_in(r),
        invitation("paul@x.be", "Paul", Role::Staff),
    )
    .await
    .unwrap();
    let staff = member(r, paul, Role::Staff);
    assert!(matches!(
        invite(&s.db, &staff, invitation("eve@x.be", "Eve", Role::Manager)).await,
        Err(IdentityError::Forbidden)
    ));
    assert!(matches!(
        members(&s.db, &staff).await,
        Err(IdentityError::Forbidden)
    ));
    assert!(matches!(
        audit_log(&s.db, &staff, None, 10).await,
        Err(IdentityError::Forbidden)
    ));
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn invitations_are_checked(pool: PgPool) {
    let s = setup(pool).await;
    let r = s.restaurant("Chez Marie").await;
    let agency = s.agency_in(r);
    for bad in [
        invitation("not-an-email", "Marie", Role::Manager),
        invitation("marie@x.be", "  ", Role::Manager),
        Invitation {
            language: "es".into(),
            ..invitation("marie@x.be", "Marie", Role::Manager)
        },
    ] {
        assert!(matches!(
            invite(&s.db, &agency, bad).await,
            Err(IdentityError::Invalid(_))
        ));
    }
    invite(
        &s.db,
        &agency,
        invitation("marie@x.be", "Marie", Role::Manager),
    )
    .await
    .unwrap();
    assert!(matches!(
        invite(
            &s.db,
            &agency,
            invitation("marie@x.be", "Marie", Role::Staff)
        )
        .await,
        Err(IdentityError::Invalid(_))
    ));
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn the_audit_log_pages_newest_first(pool: PgPool) {
    let s = setup(pool).await;
    let r = s.restaurant("Chez Marie").await;
    let agency = s.agency_in(r);
    for i in 0..5 {
        invite(
            &s.db,
            &agency,
            invitation(&format!("p{i}@x.be"), "P", Role::Manager),
        )
        .await
        .unwrap();
    }
    let first = audit_log(&s.db, &agency, None, 3).await.unwrap();
    let rest = audit_log(&s.db, &agency, Some(first[2].id), 3)
        .await
        .unwrap();
    assert_eq!((first.len(), rest.len()), (3, 2));
    let persons: Vec<String> = first
        .iter()
        .chain(&rest)
        .map(|e| e.details["person"].as_str().unwrap().to_owned())
        .collect();
    let mut sorted = persons.clone();
    sorted.sort();
    sorted.reverse();
    assert_eq!(persons, sorted, "newest (largest v7 id) first");
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn tablr_cannot_rewrite_the_audit_log_or_people(pool: PgPool) {
    let s = setup(pool).await;
    let r = s.restaurant("Chez Marie").await;
    let agency = s.agency_in(r);
    invite(
        &s.db,
        &agency,
        invitation("marie@x.be", "Marie", Role::Manager),
    )
    .await
    .unwrap();
    for sql in [
        "UPDATE audit_log SET action = 'nothing'",
        "DELETE FROM audit_log",
        "UPDATE people SET name = 'Eve'",
        "INSERT INTO people (id, email, name) VALUES (uuidv7(), 'eve@x.be', 'Eve')",
    ] {
        let mut tx = s.db.begin(&agency).await.unwrap();
        let err = sqlx::query(sql).execute(&mut *tx).await.unwrap_err();
        assert_eq!(
            err.as_database_error().and_then(|e| e.code()).as_deref(),
            Some("42501"),
            "{sql}"
        );
    }
    // Invitations need a Restaurant.
    let err = sqlx::query("SELECT person_for_invitation('eve@x.be', 'Eve', 'fr')")
        .execute(&s.pool)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("inside a Restaurant"), "{err}");
}

#[sqlx::test(migrator = "tablr_platform::db::MIGRATOR")]
async fn managing_members_needs_a_recent_confirmation(pool: PgPool) {
    let s = setup(pool).await;
    let r = s.restaurant("Chez Marie").await;
    let marie = invite(
        &s.db,
        &s.agency_in(r),
        invitation("marie@x.be", "Marie", Role::Manager),
    )
    .await
    .unwrap();
    let unconfirmed = Actor {
        confirmed: false,
        ..member(r, marie, Role::Manager)
    };
    assert!(matches!(
        invite(
            &s.db,
            &unconfirmed,
            invitation("paul@x.be", "Paul", Role::Staff)
        )
        .await,
        Err(IdentityError::NeedsConfirmation)
    ));
    assert!(matches!(
        remove(&s.db, &unconfirmed, marie).await,
        Err(IdentityError::NeedsConfirmation)
    ));
    // Reading needs no confirmation.
    assert_eq!(members(&s.db, &unconfirmed).await.unwrap().len(), 1);
    audit_log(&s.db, &unconfirmed, None, 10).await.unwrap();
}
