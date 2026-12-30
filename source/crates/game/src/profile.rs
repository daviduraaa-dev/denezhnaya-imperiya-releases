//! Профиль кадра поверх трассировки Bevy: сколько миллисекунд за кадр занимает каждая система и на
//! скольких потоках. Собирается только с `--features profile`, печатает `bench.rs` после отрезка.
//! Русские строки здесь для журнала разработчика, без перевода.

use bevy::{
    log::{
        BoxedLayer,
        tracing::{
            Subscriber,
            field::{Field, Visit},
            span::{Attributes, Id},
        },
        tracing_subscriber::{Layer, layer::Context, registry::LookupSpan},
    },
    prelude::*,
};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    fmt::{Debug, Write},
    sync::Mutex,
    thread::ThreadId,
    time::Instant,
};

#[derive(Default)]
struct Row {
    total: f64,
    worst: f64,
    count: u32,
    threads: HashSet<ThreadId>,
}

static ROWS: Mutex<Option<HashMap<String, Row>>> = Mutex::new(None);

thread_local! {
    static OPEN: RefCell<Vec<(u64, Instant)>> = const { RefCell::new(Vec::new()) };
}

struct Name(String);

impl Visit for Name {
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        if field.name() == "name" {
            let _ = write!(self.0, " {value:?}");
        }
    }
}

struct Spans;

impl<S: Subscriber + for<'a> LookupSpan<'a>> Layer<S> for Spans {
    fn on_new_span(&self, attrs: &Attributes<'_>, id: &Id, ctx: Context<'_, S>) {
        let mut name = Name(attrs.metadata().name().to_owned());
        attrs.record(&mut name);
        if let Some(span) = ctx.span(id) {
            span.extensions_mut().insert(name);
        }
    }

    fn on_enter(&self, id: &Id, _: Context<'_, S>) {
        OPEN.with_borrow_mut(|open| open.push((id.into_u64(), Instant::now())));
    }

    fn on_exit(&self, id: &Id, ctx: Context<'_, S>) {
        let now = Instant::now();
        let begun = OPEN.with_borrow_mut(|open| {
            let i = open.iter().rposition(|(o, _)| *o == id.into_u64())?;
            Some(open.swap_remove(i).1)
        });
        let (Some(begun), Some(span)) = (begun, ctx.span(id)) else {
            return;
        };
        let ms = (now - begun).as_secs_f64() * 1000.0;
        let extensions = span.extensions();
        let Some(Name(name)) = extensions.get::<Name>() else {
            return;
        };
        let mut rows = ROWS.lock().unwrap();
        let Some(rows) = rows.as_mut() else { return };
        if !rows.contains_key(name) {
            rows.insert(name.clone(), Row::default());
        }
        let row = rows.get_mut(name).unwrap();
        row.total += ms;
        row.worst = row.worst.max(ms);
        row.count += 1;
        row.threads.insert(std::thread::current().id());
    }
}

pub fn layer(_: &mut App) -> Option<BoxedLayer> {
    Some(Box::new(Spans))
}

/// Время проходов на видеокарте, мс: сглаженные значения Bevy.
pub fn gpu(store: &bevy::diagnostic::DiagnosticsStore) -> String {
    let mut rows: Vec<_> = store
        .iter()
        .filter(|d| d.path().as_str().ends_with("elapsed_gpu"))
        .filter_map(|d| Some((d.path().as_str(), d.average()?)))
        .collect();
    rows.sort_by(|a, b| b.1.total_cmp(&a.1));
    rows.iter().fold(String::new(), |mut out, (name, ms)| {
        let _ = writeln!(out, "  GPU {ms:7.3} мс  {name}");
        out
    })
}

/// Начать отрезок заново.
pub fn begin() {
    *ROWS.lock().unwrap() = Some(HashMap::new());
}

/// Самое дорогое с начала отрезка: мс на кадр, худший раз, вызовов на кадр, потоков.
pub fn end(frames: usize) -> String {
    table(frames, |r| r.total)
}

/// То же, но сначала самые долгие одиночные вызовы: чей кадр затянулся.
pub fn worst(frames: usize) -> String {
    table(frames, |r| r.worst)
}

fn table(frames: usize, key: fn(&Row) -> f64) -> String {
    let mut rows: Vec<_> = ROWS
        .lock()
        .unwrap()
        .take()
        .unwrap_or_default()
        .into_iter()
        .collect();
    rows.sort_by(|a, b| key(&b.1).total_cmp(&key(&a.1)));
    let frames = frames as f64;
    rows.iter()
        .take(90)
        .fold(String::new(), |mut out, (name, r)| {
            let _ = writeln!(
                out,
                "  {:7.3} мс  худший {:7.2}  ×{:<6.2} потоков {:<2} {name}",
                r.total / frames,
                r.worst,
                f64::from(r.count) / frames,
                r.threads.len(),
            );
            out
        })
}
