// Like Vencord's ForceOwnerCrown by D3SOX and Nickyux: the owner's crown is
// drawn in every server, not just the small ones. The crown itself is
// Discord's; this takes the runtime tweak that keeps its drawing on.

use std::cell::RefCell;

use sunbird::plugin::{
   log::{
      Level,
      write,
   },
   tweaks::{
      Held,
      take,
   },
};
use sunbird_sdk::Tweak;

thread_local! {
   static HELD: RefCell<Option<Held>> = const { RefCell::new(None) };
}

struct ForceOwnerCrown;

#[sunbird_sdk::plugin(
   grants: [],
   description: "Forces the owner crown next to usernames even in servers large enough to hide it",
   version: "1.0.0",
   author: "michei69",
)]
impl Plugin for ForceOwnerCrown {
   async fn init() -> Result<(), String> {
      match take(Tweak::ForceOwnerCrown.name()) {
         Ok(held) => HELD.set(Some(held)),
         Err(err) => {
            write(
               Level::Warn,
               &format!(
                  "this build of Phoenix cannot force the owner crown: {}",
                  err.name()
               ),
            );
         },
      }
      Ok(())
   }
}
