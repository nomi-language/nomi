//! The editors of std's reference, each a test of a module (`StdlibReference`
//! in vmhost).

use nomi_compile::command::program::{read_std, Unmade};
use nomi_compile::load::Loaded;
use nomi_syntax::token::Pos;
use nomi_text::quote::quote;

/// What the test of an editor is called.
pub const TEST: &str = "reference";

/// The module of std that is `module`, with the test of an editor at the end of
/// its text: `body`, after the imports `context`.
pub fn loaded(module: &str, body: &str, context: &str) -> Result<Loaded, Unmade> {
    let module = module.strip_prefix("std/").unwrap_or(module);
    let module = module.strip_suffix(".nomi").unwrap_or(module);
    let mut loaded = read_std(&format!("std/{module}"))?;
    let sources = &mut loaded.sources;
    let Some(entry) = sources.entry else {
        let name = quote(module.as_bytes());
        return Err(Unmade::Other(format!("unknown stdlib module {name}")));
    };
    let indented = |text: &str| {
        let lines = text.trim_end_matches('\n').split('\n');
        lines.map(|x| format!("  {x}\n")).collect::<String>()
    };
    let context = match context.trim() {
        "" => String::new(),
        context => indented(context),
    };
    let own = sources[entry].text.trim_end_matches('\n');
    let text = format!("{own}\n\ntest \"{TEST}\"\n{context}{}end\n", indented(body));
    let why = sources.replace(entry, &text).err();
    if let Some(why) = why {
        let why = why.at(Pos::default());
        return Err(Unmade::Other(format!("std/{module}.nomi:{why}")));
    }
    Ok(loaded)
}
