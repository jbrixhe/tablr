# Tablr

A table booking service run for client restaurants and included in their website hosting package. Guests only ever see the restaurant's brand.

## People and organisations

**Restaurant**:
A client business whose tables can be booked through Tablr.
_Avoid_: Tenant, venue, client, account

**Guest**:
A person who books at a Restaurant. Each Restaurant has its own Guests, with their visit history and notes; nothing about a Guest is shared between Restaurants. Within a Restaurant, Bookings with the same email address or phone number belong to the same Guest; a walk-in who gives no details has no Guest.
_Avoid_: Customer, user, diner

**Anonymised Guest**:
A Guest whose name, contact details and notes were removed, because they asked a Manager to delete them or because their last Booking is older than the Restaurant's retention period. Their past Bookings still count in the Restaurant's history, without saying who made them.
_Avoid_: Deleted guest, archived guest

**Agency**:
The business that runs Tablr and sets up Restaurants as part of their website hosting package.
_Avoid_: Platform owner, operator, super-admin

**Staff**:
People working for a Restaurant who manage its Bookings and Schedule Exceptions.
_Avoid_: Admin, employee, host

**Membership**:
A person's role (Manager or Staff) at one Restaurant. One person can have Memberships at several Restaurants.
_Avoid_: Employment, access, seat

**Paired Device**:
A shared device, such as the front-desk tablet, that a Manager has linked to a Restaurant and that acts with Staff rights without a personal login.
_Avoid_: Kiosk, terminal, shared account

**Manager**:
A member of Staff who may also change the Restaurant's Tables, Table Combinations, Areas, Weekly Schedule and booking rules.
_Avoid_: Owner, admin

**AI Assistant**:
A Guest's own general-purpose AI (such as ChatGPT or Claude) that searches the Directory or books on the Guest's behalf without going through the Booking Widget.
_Avoid_: Bot, agent, voice agent

**Audit Log**:
The record of sensitive actions taken in a Restaurant, by whom and when, including everything the Agency does there. A Restaurant's Managers can read it.
_Avoid_: History, activity feed, event log

**Sensitive Action**:
An action that requires a person to confirm their identity again if they haven't recently, such as changing Tables or booking rules, managing Memberships, or exporting or deleting Guests.
_Avoid_: Admin action, protected action

## Bookings

**Booking**:
A Guest's claim to be seated at a Restaurant at a given time for a given Party Size.
_Avoid_: Reservation, appointment

**Unverified Booking**:
A Booking made through an AI Assistant that holds its Tables only briefly, until the Guest confirms it by email.
_Avoid_: Draft booking, hold

**Pending Booking**:
A Booking waiting for Staff to confirm or decline it. It holds its Tables, except for a party too large for any Table or Table Combination, which waits without Tables and is given them by Staff when they confirm it. It is declined automatically if Staff don't respond in time.
_Avoid_: Request, enquiry, tentative booking

**Confirmed Booking**:
A Booking the Restaurant has committed to honour, either instantly or after Staff approval.
_Avoid_: Accepted booking, approved booking

**Cancelled Booking**:
A Booking the Guest or the Restaurant called off. Its Tables are free again.
_Avoid_: Deleted booking, void

**Declined Booking**:
A Pending Booking the Restaurant turned down, or that Staff did not answer in time. Its Tables are free again.
_Avoid_: Rejected booking, refused booking

**Expired Booking**:
An Unverified Booking the Guest did not confirm in time. Its Tables are free again.
_Avoid_: Lapsed booking, timed-out booking

**Approval Threshold**:
The Party Size from which a Restaurant requires Staff approval, so that a new Booking starts as a Pending Booking. A party too large for any Table or Table Combination always starts as a Pending Booking. A Guest cannot change a Confirmed Booking so that it would need approval; they contact the Restaurant.
_Avoid_: Large group limit, manual approval size

**Largest Online Party**:
The largest Party Size a Guest may book online; larger groups are asked to call the Restaurant. Staff are not limited by it.
_Avoid_: Max group size, party limit

**Booking Window**:
How far ahead a Guest may book online. Staff are not limited by it.
_Avoid_: Booking horizon, advance limit

**Minimum Notice**:
How long before arrival a Guest must book online at the latest. Staff are not limited by it.
_Avoid_: Lead time, cutoff

**Change Cutoff**:
The optional time before a Seating after which a Guest can no longer change or cancel their Booking themselves and must contact the Restaurant.
_Avoid_: Cancellation deadline, lock time

**Arrived**:
The outcome of a Booking whose Guest turned up, recorded by Staff.
_Avoid_: Seated, honoured, completed

**No-show**:
The outcome of a Booking whose Guest did not turn up and did not cancel, recorded by Staff. Its Tables are free again for the rest of the Seating.
_Avoid_: Missed booking, absent

**Party Size**:
The number of people a Booking is for.
_Avoid_: Covers, pax, guest count

**Channel**:
The way a Booking was made: Booking Widget, Staff, or AI Assistant.
_Avoid_: Source, origin

**Booking Widget**:
The booking form, branded as the Restaurant, embedded in the Restaurant's website.
_Avoid_: Plugin, booking page

**Booking Link**:
A shareable address that opens a Restaurant's Booking Widget already filled in with a date, Party Size, Area and language.
_Avoid_: Deep link, prefill URL

**Manage Link**:
The private address, given only to the Guest, from which they see, change or cancel their own Booking (and confirm it, when an AI Assistant made it). Whoever holds it can manage that one Booking.
_Avoid_: Booking token, magic link

## Restaurant information

**Restaurant Profile**:
The single description of a Restaurant (cuisines and features from Tablr's lists, price range, speciality, description in each language, address, map location and contact details) that feeds both the Directory and the Restaurant's website.
_Avoid_: Listing, restaurant page, metadata

**Booking Note**:
The Restaurant's own words shown to a Guest in the Booking Widget before they confirm a Booking.
_Avoid_: Widget message, disclaimer

**Confirmation Note**:
The Restaurant's own words added to the email confirming a Booking.
_Avoid_: Email footer, custom message

**Cancellation Policy**:
The Restaurant's own words telling Guests what it expects when they cancel, shown with the Booking and in emails.
_Avoid_: Terms, no-show policy

**Directory**:
The searchable list of Restaurants whose Profiles AI Assistants can search. Restaurants are listed unless they opt out.
_Avoid_: Marketplace, catalogue, search index

## Tables and Seatings

**Seating**:
A meal period set by a Restaurant, such as lunch or dinner, during which each Table can be booked at most once. The Guest may arrive at any time from its start until its Last Arrival.
_Avoid_: Sitting, shift, service, slot

**Last Arrival**:
The latest time a Guest may arrive in a Seating, set per Seating. Guests choose an arrival time up to it; the Table is still held until the Seating ends.
_Avoid_: Last seating, kitchen close, cutoff

**Weekly Schedule**:
The Seatings a Restaurant offers on each day of a normal week.
_Avoid_: Opening hours, timetable

**Schedule Exception**:
A dated override of the Weekly Schedule: either closed, or a different set of Seatings for that date or date range.
_Avoid_: Holiday, closure, special day

**Hold Period**:
The time during which a Booking holds its Tables. For now it always covers the whole Seating, whatever the Guest's arrival time.
_Avoid_: Duration, turn time, booking length

**Table**:
A physical place to seat a party, owned by a Restaurant, with a minimum and maximum Party Size. Guests never choose a Table.
_Avoid_: Seat, spot

**Table Combination**:
A set of Tables that a Restaurant has declared can be pushed together to seat a larger party, and that is assigned as a unit.
_Avoid_: Merged table, joined table, table group

**Area**:
A named part of a Restaurant, such as the terrace or the bar, that contains Tables.
_Avoid_: Zone, section, room

**Requested Area**:
The Area a Guest has chosen when booking, if any. The Booking can only be given Tables in that Area.
_Avoid_: Area preference, seating request, table request
