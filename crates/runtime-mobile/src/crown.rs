//! The owner crown on phones.
//!
//! Phoenix's member list draws `res://ic_mana_crown` after the owner's name
//! only in guilds small enough to show it. Phones have no owner flag to force,
//! so this adds a member-name decoration whose answer is the same image, and
//! only when the row does not already draw it. The guild owner comes from
//! Phoenix's cache, asked once each time a member list opens.

use std::sync::{
   Mutex,
   PoisonError,
   atomic::{
      AtomicU64,
      Ordering,
   },
};

use phoenix_runtime::store;
use serde::Deserialize;

use crate::patches::{
   self,
   Contribution,
   ContributionId,
   Outcome,
   Rendered,
   targets::Target,
};

/// Discord's crown drawable in the member list.
const CROWN: &str = "res://ic_mana_crown";
/// The tint Discord gives it: a 32-bit ARGB gold.
const TINT: i64 = 0xFFEA_9800;

/// The decoration this tweak added, and the handle the plugin holds it with.
static HELD: Mutex<Option<(ContributionId, u64)>> = Mutex::new(None);
/// Bumped when a member list opens, so the cached owner is asked again.
static GENERATION: AtomicU64 = AtomicU64::new(1);
/// The generation the cached owner was read for, and the owner id.
static OWNER: Mutex<Option<(u64, Option<String>)>> = Mutex::new(None);

/// Marks the cached owner stale: the member list opened for another channel.
pub fn opened() {
   GENERATION.fetch_add(1, Ordering::Relaxed);
}

/// Adds the crown decoration, held until the plugin drops the tweak.
pub fn take() -> u64 {
   let id = ContributionId::next();
   patches::add(Contribution {
      id,
      plugin: "force-owner-crown".to_owned(),
      target: Target::Member,
      label: "Owner crown".to_owned(),
      icon: None,
      tint: None,
      danger: false,
      priority: 0,
      conditional: false,
   });
   let handle = crate::bridge::next_handle();
   *HELD.lock().unwrap_or_else(PoisonError::into_inner) = Some((id, handle));
   handle
}

/// Takes the decoration down for `handle`, or tells whether the handle is ours.
pub fn release(handle: u64) -> bool {
   let mut held = HELD.lock().unwrap_or_else(PoisonError::into_inner);
   let Some((id, ours)) = *held else {
      return false;
   };
   if ours != handle {
      return false;
   }
   patches::remove(id);
   *held = None;
   true
}

/// What the crown decoration draws for `user`, or `None` when the contribution
/// is not ours.
pub fn evaluate(contribution: ContributionId, user: &str) -> Option<Outcome> {
   let ours = HELD
      .lock()
      .unwrap_or_else(PoisonError::into_inner)
      .is_some_and(|(id, _)| id == contribution);
   if !ours {
      return None;
   }
   let owner = owner_of_open_channel();
   let crown = owner.as_deref() == Some(user) && !patches::member_has_crown(user);
   Some(Outcome::Text(crown.then(|| {
      Rendered {
         text:      String::new(),
         color:     None,
         tint:      None,
         icon_tint: Some(TINT),
         icons:     vec![CROWN.to_owned()],
      }
   })))
}

/// The owner of the guild the open channel belongs to, from Phoenix's cache.
fn owner_of_open_channel() -> Option<String> {
   let generation = GENERATION.load(Ordering::Relaxed);
   {
      let cached = OWNER.lock().unwrap_or_else(PoisonError::into_inner);
      if let Some((at, owner)) = &*cached
         && *at == generation
      {
         return owner.clone();
      }
   }
   let owner = read_owner();
   *OWNER.lock().unwrap_or_else(PoisonError::into_inner) = Some((generation, owner.clone()));
   owner
}

fn read_owner() -> Option<String> {
   let state = phoenix_runtime::state()?;
   let database = store::database(&state.files_dir())
      .inspect_err(|err| log::warn!("crown: {err}"))
      .ok()?;
   let selected = store::meta(&database, "selected")
      .inspect_err(|err| log::warn!("crown: selected: {err}"))
      .ok()
      .flatten()?;
   let selected: Selected = serde_json::from_str(&selected).ok()?;
   let channel: String = selected.channel_id?.into();
   let rows = store::query(
      &database,
      "SELECT CAST(g.v AS TEXT) AS v FROM channels c JOIN guilds g ON g.k = substr(c.k, 1, 20) \
       WHERE c.k LIKE ? LIMIT 1",
      &[format!("%:{channel:0>20}")],
   )
   .inspect_err(|err| log::warn!("crown: guild: {err}"))
   .ok()?;
   let guild: Guild = serde_json::from_str(rows.first("v")?.text()?).ok()?;
   Some(guild.properties.owner_id?.into())
}

/// A snowflake, which Phoenix's cache keeps as a string or a number.
#[derive(Deserialize)]
#[serde(untagged)]
enum Snowflake {
   Text(String),
   Number(u64),
}

impl From<Snowflake> for String {
   fn from(id: Snowflake) -> Self {
      match id {
         Snowflake::Text(text) => text,
         Snowflake::Number(number) => number.to_string(),
      }
   }
}

#[derive(Deserialize)]
struct Selected {
   channel_id: Option<Snowflake>,
}

#[derive(Deserialize)]
struct Guild {
   properties: Properties,
}

#[derive(Deserialize)]
struct Properties {
   owner_id: Option<Snowflake>,
}
