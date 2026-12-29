//! The sealed box a plugin runs in. It has its own memory and nothing else: no files, no clock, no network, no other
//! programs. The one way out is to ask Sandstone, which looks at what was allowed before it does anything. A plugin
//! that never ends or wants too much memory is stopped, and Sandstone goes on.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use rune_json::Value;
use wasmi::{AsContext, AsContextMut, Caller, Config, Engine, Error, Extern, Instance, Linker, Memory, Module, Store, StoreLimits, StoreLimitsBuilder, TrapCode, TypedFunc};

use super::about::About;

/// A file larger than this is no plugin.
pub const LARGEST: usize = 8 << 20;
const MEMORY: usize = 96 << 20;
/// Steps for one event: some seconds of hard work on a slow phone. Steps that are left don't add up.
const STEPS: u64 = 2_000_000_000;
/// One message to it or from it.
const MESSAGE: usize = 8 << 20;
/// Questions during one event.
const ASKS: u32 = 20_000;
/// What it says when it stops by itself.
const LAST_WORDS: usize = 600;

/// Answers what the plugin asks. `Err` ends it.
pub type Host = Box<dyn FnMut(&Value) -> Value + Send>;

struct Inside {
    limits: StoreLimits,
    host: Host,
    answer: Vec<u8>,
    asks: u32,
    broke: String,
    ended: Arc<AtomicBool>,
}

pub struct Cell {
    store: Store<Inside>,
    memory: Memory,
    room: TypedFunc<u32, u32>,
    hear: TypedFunc<(), u64>,
}

fn engine() -> Engine {
    let mut c = Config::default();
    // The same everywhere, and nothing that only few plugins would ever use.
    c.consume_fuel(true).set_max_recursion_depth(2000).wasm_tail_call(false).wasm_multi_memory(false).wasm_custom_page_sizes(false).wasm_wide_arithmetic(false).allow_start_fn(false);
    Engine::new(&c)
}

fn load(wasm: &[u8]) -> Result<Module, String> {
    if wasm.len() > LARGEST { return Err("It is larger than 8 MB.".into()) }
    if !wasm.starts_with(b"\0asm") { return Err("This file isn\u{2019}t a plugin.".into()) }
    Module::new(&engine(), wasm).map_err(|_| "This file is damaged, or needs something that Sandstone doesn\u{2019}t have.".into())
}

/// What a file says about itself, without running any of it.
pub fn about(wasm: &[u8]) -> Result<About, String> {
    About::read(&says(wasm)?)
}

/// The same as it is written in the file.
pub fn says(wasm: &[u8]) -> Result<String, String> {
    let m = load(wasm)?;
    let mut all = m.custom_sections().filter(|s| s.name() == "sandstone");
    let one = all.next().ok_or("This file isn\u{2019}t a plugin for Sandstone. It doesn\u{2019}t say what it is.")?;
    if all.next().is_some() { return Err("It says twice what it is.".into()) }
    for i in m.imports() {
        if i.module() != "sandstone" || !matches!(i.name(), "ask" | "answer" | "broke") { return Err(format!("It wants \u{201c}{} {}\u{201d}, which plugins don\u{2019}t have.", i.module(), i.name())) }
    }
    Ok(std::str::from_utf8(one.data()).map_err(|_| "What it says about itself isn\u{2019}t text.")?.to_owned())
}

fn memory(c: &Caller<'_, Inside>) -> Result<Memory, Error> {
    match c.get_export("memory") { Some(Extern::Memory(m)) => Ok(m), _ => Err(Error::new("it has no memory")) }
}

/// The bytes it points at, or an end: a plugin that points outside its own box is broken.
fn bytes(all: &[u8], at: u32, len: u32) -> Option<&[u8]> {
    all.get(at as usize..(at as usize).checked_add(len as usize)?)
}

impl Cell {
    /// `ended` stops it from outside, at its next question.
    pub fn new(wasm: &[u8], host: Host, ended: Arc<AtomicBool>) -> Result<Cell, String> {
        let module = load(wasm)?;
        let limits = StoreLimitsBuilder::new().memory_size(MEMORY).table_elements(200_000).instances(1).memories(1).tables(8).trap_on_grow_failure(false).build();
        let mut store = Store::new(module.engine(), Inside { limits, host, answer: Vec::new(), asks: 0, broke: String::new(), ended });
        store.limiter(|s| &mut s.limits);
        store.set_fuel(STEPS).map_err(|e| e.to_string())?;
        let mut l = Linker::<Inside>::new(module.engine());
        let wrong = |e: Error| e.to_string();
        l.func_wrap("sandstone", "ask", |mut c: Caller<'_, Inside>, at: u32, len: u32| -> Result<u32, Error> {
            let m = memory(&c)?;
            let (all, s) = m.data_and_store_mut(c.as_context_mut());
            s.asks += 1;
            if s.ended.load(Ordering::Relaxed) { return Err(Error::new("ended")) }
            if s.asks > ASKS || len as usize > MESSAGE { return Err(Error::new("it asks too much")) }
            let words = bytes(all, at, len).ok_or_else(|| Error::new("it points outside its memory"))?;
            let q = std::str::from_utf8(words).ok().and_then(|w| rune_json::parse_owned(w).ok()).unwrap_or(Value::Null);
            let a = (s.host)(&q);
            // It could have been taken away while it waited.
            if s.ended.load(Ordering::Relaxed) { return Err(Error::new("ended")) }
            s.answer = rune_json::to_string(&a).unwrap_or_else(|_| "null".into()).into_bytes();
            if s.answer.len() > MESSAGE { s.answer = br#"{"no":"That is too much at once."}"#.to_vec() }
            Ok(s.answer.len() as u32)
        }).map_err(|e| e.to_string())?;
        l.func_wrap("sandstone", "answer", |mut c: Caller<'_, Inside>, at: u32| -> Result<(), Error> {
            let m = memory(&c)?;
            let (all, s) = m.data_and_store_mut(c.as_context_mut());
            let a = std::mem::take(&mut s.answer);
            let to = (at as usize).checked_add(a.len()).and_then(|end| all.get_mut(at as usize..end)).ok_or_else(|| Error::new("it points outside its memory"))?;
            to.copy_from_slice(&a);
            Ok(())
        }).map_err(|e| e.to_string())?;
        l.func_wrap("sandstone", "broke", |mut c: Caller<'_, Inside>, at: u32, len: u32| -> Result<(), Error> {
            let m = memory(&c)?;
            let (all, s) = m.data_and_store_mut(c.as_context_mut());
            s.broke = bytes(all, at, len.min(LAST_WORDS as u32)).map(|w| String::from_utf8_lossy(w).into_owned()).unwrap_or_default();
            Ok(())
        }).map_err(|e| e.to_string())?;
        let i: Instance = l.instantiate_and_start(&mut store, &module).map_err(wrong)?;
        let memory = i.get_memory(&store, "memory").ok_or("It has no memory.")?;
        let room = i.get_typed_func(&store, "sandstone_room").map_err(|_| "It has no sandstone_room.")?;
        let hear = i.get_typed_func(&store, "sandstone_hear").map_err(|_| "It has no sandstone_hear.")?;
        Ok(Cell { store, memory, room, hear })
    }

    /// Tells it something, and gives what it answers. After an error it has to be started again.
    pub fn tell(&mut self, m: &Value) -> Result<Value, String> {
        let words = rune_json::to_string(m).map_err(|e| e.to_string())?;
        self.store.set_fuel(STEPS).map_err(|e| e.to_string())?;
        self.store.data_mut().asks = 0;
        self.said(words.as_bytes()).map_err(|e| {
            let broke = std::mem::take(&mut self.store.data_mut().broke);
            match e.as_trap_code() {
                Some(TrapCode::OutOfFuel) => "It took too long.".into(),
                Some(TrapCode::GrowthOperationLimited | TrapCode::MemoryOutOfBounds) if broke.is_empty() => "It wanted too much memory.".into(),
                Some(TrapCode::StackOverflow) => "It went around in circles.".into(),
                _ if !broke.is_empty() => broke,
                _ => format!("It broke: {e}."),
            }
        })
    }

    fn said(&mut self, words: &[u8]) -> Result<Value, Error> {
        let at = self.room.call(&mut self.store, words.len() as u32)?;
        self.memory.write(&mut self.store, at as usize, words).map_err(|_| Error::new("it gave no room"))?;
        let got = self.hear.call(&mut self.store, ())?;
        let (at, len) = ((got >> 32) as u32, got as u32);
        if len as usize > MESSAGE { return Err(Error::new("it says too much at once")) }
        let all = self.memory.data(self.store.as_context());
        let words = bytes(all, at, len).ok_or_else(|| Error::new("it points outside its memory"))?;
        std::str::from_utf8(words).ok().and_then(|w| rune_json::parse_owned(w).ok()).ok_or_else(|| Error::new("it doesn\u{2019}t answer in JSON"))
    }
}
