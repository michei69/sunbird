//! The owner crown's gate on a member list row.
//!
//! The row renderer (`rows::member_row`) draws the crown when its props flag is
//! set. On build 2383 the row props carry that byte at +3, copied from the
//! selector's member row, and the renderer's list context holds the guild id at
//! +8 when its tag is 1 (a guild list, as opposed to a group DM). The runtime
//! forces the flag for the guild owner, which the selector clears in large
//! guilds.

use phoenix_hook::pattern::Pattern;

use crate::{
   Found,
   index::{
      Func,
      Index,
   },
   locate::rows,
};

/// `mov rax,[rsp+props]; cmp byte [rax+flag],1; jne; cmp byte
/// [rsp+no-access],0xff`
const GATE: Pattern = Pattern::new("48 8B 44 24 ?? 80 78 ?? 01 75 ?? 80 BC 24");

/// `cmp dword [rsp+context],1; jne; mov r12,[rsp+context+8]`
const CONTEXT: Pattern = Pattern::new("83 7C 24 ?? 01 75 ?? 4C 8B 64 24 ??");

/// `mov rax,[rsp+props]; mov rax,[rax+user]; mov [rsp+row],rax`
const USER: Pattern = Pattern::new("48 8B 44 24 ?? 48 8B 40 ?? 48 89 44 24 ??");

/// What the runtime reads to force the crown.
#[derive(Clone, Copy, Debug, serde::Deserialize, serde::Serialize)]
pub struct Crown {
   /// The member row renderer entry.
   pub render: usize,
   /// The props byte that says the row's user owns the guild.
   pub flag:   usize,
   /// The row props' user id.
   pub user:   usize,
   /// The list context's guild id.
   pub guild:  usize,
}

/// Locates the row renderer and the two fields it reads.
pub fn crown(ix: &Index<'_>) -> Found<Crown> {
   if !matches!(ix.isa, crate::index::Isa::X86_64 { .. }) {
      return Err("owner crown: an x86-64 build only".to_owned());
   }
   let row = rows::member_row(ix)?;
   let func = ix.func(row.func)?;
   let gate = one(ix, &func, GATE, "the owner gate")?;
   let flag = usize::from(read_byte(ix, gate + 7, "the owner flag")?);
   let user = one(ix, &func, USER, "the user id")?;
   let user = usize::from(read_byte(ix, user + 8, "the user id offset")?);
   let context = one(ix, &func, CONTEXT, "the guild context")?;
   let tag = usize::from(read_byte(ix, context + 3, "the context tag")?);
   let id = usize::from(read_byte(ix, context + 11, "the guild id")?);
   let guild = id
      .checked_sub(tag)
      .filter(|offset| *offset == 8)
      .ok_or_else(|| format!("owner crown: the context reads {tag:#x} and {id:#x}"))?;
   Ok(Crown {
      render: row.func,
      flag,
      user,
      guild,
   })
}

/// The one match of `pattern` inside `func`.
fn one(ix: &Index<'_>, func: &Func<'_>, pattern: Pattern, what: &str) -> Found<usize> {
   let found = ix
      .image
      .scan(pattern)
      .into_iter()
      .filter(|at| (func.start..func.end).contains(at))
      .collect::<Vec<_>>();
   let [at] = found.as_slice() else {
      return Err(format!(
         "owner crown: {what} matched {} times in the row renderer",
         found.len()
      ));
   };
   Ok(*at)
}

fn read_byte(ix: &Index<'_>, at: usize, what: &str) -> Found<u8> {
   ix.image
      .read(at, 1)
      .and_then(|bytes| bytes.first().copied())
      .ok_or_else(|| format!("owner crown: {what} at {at:#x} is unmapped"))
}
