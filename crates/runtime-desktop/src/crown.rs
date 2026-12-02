//! Forces the owner crown in every server.
//!
//! Phoenix's member list row renderer draws the crown when its props' owner
//! flag is 1, and the selector that builds the row clears that flag in servers
//! large enough to hide it. The props also carry the row's user id, and the
//! renderer's list context carries the guild id, so the detour sets the flag
//! back to 1 when the row is the guild's owner. The owner ids come from
//! Phoenix's own store, read once when a plugin takes the tweak.

use std::{
   collections::HashMap,
   ffi::c_void,
   ptr,
   sync::{
      OnceLock,
      atomic::{
         AtomicBool,
         AtomicUsize,
         Ordering,
      },
   },
};

use phoenix_hook::image::Image;

use crate::located::{
   self,
   LazyIndex,
};

/// The crown the row renderer draws: `(sret, props, kind, context, ...)`.
/// Builds have added arguments silently, so the detour forwards more than this
/// one reads.
type RowRenderFn = unsafe extern "C" fn(
   sret: *mut c_void,
   props: *mut u8,
   kind: u32,
   context: *const u64,
   a4: usize,
   a5: usize,
   a6: usize,
   a7: usize,
   a8: usize,
   a9: usize,
   a10: usize,
   a11: usize,
) -> *mut c_void;

static ORIGINAL: OnceLock<RowRenderFn> = OnceLock::new();
/// Held while a plugin takes the tweak.
static FORCE: AtomicBool = AtomicBool::new(false);
/// The row props' owner flag, read from the build.
static FLAG: AtomicUsize = AtomicUsize::new(3);
/// The row props' user id, read from the build.
static USER: AtomicUsize = AtomicUsize::new(16);
/// The list context's guild id, read from the build.
static GUILD: AtomicUsize = AtomicUsize::new(8);
/// Guild id to owner id, from Phoenix's store.
static OWNERS: OnceLock<HashMap<u64, u64>> = OnceLock::new();

/// Hooks the member row renderer from [`crate::prepare`].
pub fn install(image: &Image<'static>, ix: &LazyIndex<'_>) {
   let found = match located::CROWN.get(ix) {
      Ok(found) => found,
      Err(err) => {
         log::warn!("desktop crown: {err}, large servers keep hiding the owner crown");
         return;
      },
   };
   FLAG.store(found.flag, Ordering::Release);
   USER.store(found.user, Ordering::Release);
   GUILD.store(found.guild, Ordering::Release);
   // SAFETY: runs from `prepare` before Discord's threads execute, and
   // `row_detour` forwards the renderer's own arguments.
   let trampoline =
      match unsafe { image.hook_entry(found.render, row_detour as *const () as usize) } {
         Ok(trampoline) => trampoline,
         Err(err) => {
            log::warn!("desktop crown: member row hook failed: {err}");
            return;
         },
      };
   // SAFETY: `trampoline` replays the displaced prologue and continues in the
   // renderer, so it has the renderer's ABI.
   let original = unsafe { std::mem::transmute::<usize, RowRenderFn>(trampoline) };
   let _ = ORIGINAL.set(original);
   log::info!(
      "desktop crown: hooked member row @ {:#x} (flag +{:#x}, user +{:#x}, guild +{:#x})",
      found.render,
      found.flag,
      found.user,
      found.guild
   );
}

/// Whether this build's member rows were hooked at all.
pub fn ready() -> bool {
   ORIGINAL.get().is_some()
}

/// Forces the crown while any plugin holds the tweak.
pub fn force(on: bool) {
   if on {
      let owners = OWNERS.get_or_init(owners);
      log::info!("desktop crown: forcing {} guild owners", owners.len());
   }
   FORCE.store(on, Ordering::Release);
}

unsafe extern "C" fn row_detour(
   sret: *mut c_void,
   props: *mut u8,
   kind: u32,
   context: *const u64,
   a4: usize,
   a5: usize,
   a6: usize,
   a7: usize,
   a8: usize,
   a9: usize,
   a10: usize,
   a11: usize,
) -> *mut c_void {
   // The hook is written just before `ORIGINAL` is set, all before Discord
   // runs.
   let original = *ORIGINAL.wait();
   if FORCE.load(Ordering::Relaxed)
      && !props.is_null()
      && !context.is_null()
      // SAFETY: `props` is the row's props, tagged 1 for a member row.
      && unsafe { props.read() == 1 }
      // SAFETY: `context` is the member list's own context, tagged 1 for a
      // guild list, and holds the guild id next to the tag.
      && unsafe { context.read_unaligned() == 1 }
   {
      // SAFETY: `context` holds the guild id at the offset the locator read.
      let guild = unsafe {
         context
            .cast::<u8>()
            .add(GUILD.load(Ordering::Relaxed))
            .cast::<u64>()
            .read_unaligned()
      };
      // SAFETY: `props` is the row's props, whose user id sits at the offset
      // the locator read.
      let user = unsafe {
         props
            .add(USER.load(Ordering::Relaxed))
            .cast::<u64>()
            .read_unaligned()
      };
      let owner = OWNERS.get().and_then(|owners| owners.get(&guild)).copied();
      if owner == Some(user) {
         // SAFETY: the props belong to this render, on this thread.
         unsafe { ptr::write_volatile(props.add(FLAG.load(Ordering::Relaxed)), 1) };
      }
   }
   // SAFETY: forwards the renderer's own arguments.
   unsafe { original(sret, props, kind, context, a4, a5, a6, a7, a8, a9, a10, a11) }
}

/// Every guild's owner id from the client's cache.
fn owners() -> HashMap<u64, u64> {
   let Some(state) = phoenix_runtime::state() else {
      return HashMap::new();
   };
   let files = state.files_dir();
   let database = match phoenix_runtime::store::database(&files) {
      Ok(database) => database,
      Err(err) => {
         log::warn!("desktop crown: {err}, forcing nothing");
         return HashMap::new();
      },
   };
   let rows = match phoenix_runtime::store::query(&database, "SELECT v FROM guilds", &[]) {
      Ok(rows) => rows,
      Err(err) => {
         log::warn!("desktop crown: reading guilds failed: {err}");
         return HashMap::new();
      },
   };
   rows
      .rows
      .iter()
      .filter_map(|row| {
         let value: serde_json::Value = serde_json::from_str(row.first()?.text()?).ok()?;
         let properties = value.get("properties")?;
         let id = snowflake(properties.get("id")?)?;
         let owner = snowflake(properties.get("owner_id")?)?;
         Some((id, owner))
      })
      .collect()
}

fn snowflake(value: &serde_json::Value) -> Option<u64> {
   value
      .as_u64()
      .or_else(|| value.as_str().and_then(|text| text.parse().ok()))
}
