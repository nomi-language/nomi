//! A program's own `host fn`s that the host that loads it answers in JSON.
//!
//! Each argument crosses as the text that its type's `ToJson` writes, and the
//! result is read by its type's `FromJson`. The image has the functions that do
//! both beside each `host fn` (`HostFn` in nomi-image), as it has those of what
//! the program exports.

use std::collections::HashMap;
use std::sync::Arc;

use nomi_image::{FuncId, HostFn, StrId};
use nomi_rt::{Fault, Halt, Step, Value, RESULT};

use crate::intrinsics::{refused, Intrinsic};
use crate::native::{Cx, Native, Next};
use crate::parts::whole_payload;
use crate::program::Program;

/// Calls the host's function of this key with these arguments, the text of a
/// JSON array. It answers the text of the result, or why the call fails.
pub type HostCaller = Arc<dyn Fn(&str, &str) -> Result<String, String> + Send + Sync>;

/// A host that answers `host fn`s of the programs that it loads.
#[derive(Clone, Copy)]
pub struct HostCalls<'a> {
    /// What the host calls the list `keys`.
    pub name: &'a str,
    /// The functions that it answers. A program need not declare them all.
    pub keys: &'a [String],
    pub call: &'a HostCaller,
}

impl Program {
    /// Has `host` answer the program's own `host fn`s, or says which one it does
    /// not.
    pub(crate) fn answered_by(&mut self, host: Option<HostCalls>) -> Result<(), String> {
        let text = |id: StrId| &**self.str(id);
        let mut answers = HashMap::new();
        let listed = host.iter().flat_map(|x| x.keys);
        for key in listed.filter(|x| self.image.host_keys.iter().any(|&y| text(y) == **x)) {
            let Some(host) = host else { continue };
            let lists = format!("{} lists \"{key}\", and", host.name);
            let of = self.image.host_fns.iter().find(|x| text(x.key) == *key);
            let of = of.ok_or_else(|| {
                format!("{lists} the program's `host fn` of that key is declared where no host answers it in JSON")
            })?;
            let why = text(of.no_json);
            if !why.is_empty() {
                let signature = self.signature_of(of);
                return Err(format!("{lists} {why} (`host fn {signature}`); a host receives the arguments and answers the result as JSON values, so a function value, an opaque host type or a stream does not cross"));
            }
            let crossing = Arc::new(Crossing::new(self, of, host.call)?);
            let answer: Intrinsic = Arc::new(move |cx, _, args| {
                if args.len() != crossing.params.len() {
                    return Err(refused(&args));
                }
                cx.start(Crossed {
                    crossing: crossing.clone(),
                    args: args.into_vec(),
                    texts: Vec::new(),
                    answer: None,
                })
            });
            answers.insert(format!("project:{key}"), answer);
        }
        let mut keys = self.image.host_keys.iter().map(|&x| text(x));
        if let Some(key) = keys.find(|x| !answers.contains_key(&format!("project:{x}"))) {
            let supply = match host {
                Some(host) => format!("list its key in {}", host.name),
                None => "only what embeds the program answers one, such as the host of the reactor that `nomi build-vm --reactor` writes".into(),
            };
            return Err(format!("no host table of this runner answers {key}, a `host fn` the program declares; {supply}"));
        }
        self.answers = answers;
        Ok(())
    }

    fn signature_of(&self, of: &HostFn) -> String {
        let params = of.params.iter().map(|x| (x.name, x.ty));
        self.signature(of.name, params, of.result)
    }

    /// The declaration of a function that crosses to a host, from its name on.
    pub(crate) fn signature(
        &self,
        name: StrId,
        params: impl Iterator<Item = (StrId, StrId)>,
        result: StrId,
    ) -> String {
        let text = |id: StrId| &**self.str(id);
        let params = params.map(|(name, ty)| format!("{}: {}", text(name), text(ty)));
        let params = params.collect::<Vec<_>>().join(", ");
        let result = match text(result) {
            "" => String::new(),
            ty => format!(" -> {ty}"),
        };
        format!("{}({params}){result}", text(name))
    }
}

/// How one `host fn` crosses.
struct Crossing {
    key: String,
    /// What writes each argument.
    params: Vec<FuncId>,
    /// The type of the result, and what reads it unless that is Unit.
    result: String,
    decode: Option<FuncId>,
    call: HostCaller,
}

impl Crossing {
    fn new(program: &Program, of: &HostFn, call: &HostCaller) -> Result<Crossing, String> {
        let text = |id: StrId| program.str(id).to_string();
        let params = of.params.iter().map(|x| x.encode).collect::<Option<_>>();
        let (key, result) = (text(of.key), text(of.result));
        let missing = || {
            format!("the compiled program has nothing that writes the arguments of host function `{key}`")
        };
        Ok(Crossing {
            params: params.ok_or_else(missing)?,
            result,
            decode: of.decode,
            call: call.clone(),
            key,
        })
    }
}

/// A call that crosses: its arguments are written one after another, the host
/// answers, and its answer is read.
struct Crossed {
    crossing: Arc<Crossing>,
    args: Vec<Value>,
    /// The arguments that are written.
    texts: Vec<String>,
    /// What the host answered, once it did.
    answer: Option<String>,
}

impl Native for Crossed {
    fn resume(&mut self, _: &mut Cx<'_>, answer: Option<Value>) -> Result<Next, Halt> {
        let of = &self.crossing;
        if let (Some(read), Some(text)) = (&answer, &self.answer) {
            let record = read.as_variant();
            let held = record.and_then(|x| Some((x.variant_of(RESULT)?, whole_payload(x)?)));
            return match held {
                Some(("Ok", value)) => Ok(Step::Done(value)),
                Some((_, Value::String(why))) => Err(failed(format!(
                    "host function `{}` answered {text}, which is not a {}: {}",
                    of.key, of.result, &*why
                ))),
                _ => Err(Halt::malformed("a host's answer that is read as no Result")),
            };
        }
        match answer {
            None => {}
            Some(Value::String(text)) => self.texts.push(text.to_string()),
            Some(_) => return Err(Halt::malformed("an argument that is written as no String")),
        }
        let at = self.texts.len();
        if let (Some(&encode), Some(arg)) = (of.params.get(at), self.args.get_mut(at)) {
            return Ok(Step::Call(encode.into(), vec![std::mem::take(arg)]));
        }
        let args = format!("[{}]", self.texts.join(","));
        let text = (of.call)(&of.key, &args).map_err(failed)?;
        let Some(decode) = of.decode else {
            return Ok(Step::Done(Value::Unit));
        };
        self.answer = Some(text.clone());
        Ok(Step::Call(decode.into(), vec![Value::string(text)]))
    }
}

fn failed(why: String) -> Halt {
    Halt::Fault(Fault::new(why))
}
