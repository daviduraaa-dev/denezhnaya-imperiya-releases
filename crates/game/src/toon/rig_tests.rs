use std::{path::Path, sync::Arc};

use super::*;
use crate::toon::{
    catalog::{ModelId, of_project},
    models::{LEVELS, Library},
};

fn library(first: usize) -> Library {
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    Library::new(Arc::new(of_project()), &assets, first)
}

/// Все виды сразу, на всех ядрах: чтение и разметка по одному заняли бы полминуты.
fn every(library: &Library, test: impl Fn(&Model, ModelId, &Rig) + Sync) {
    let all = &library.catalog.models;
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(model) = all.get(i) else { return };
                    let id = ModelId(i as u16);
                    library.parts(id, LEVELS - 1);
                    test(model, id, library.rig(id).unwrap());
                }
            });
        }
    });
}

fn moves(rig: &Rig, kind: Kind) -> bool {
    rig.joints.iter().any(|j| j.kind == kind)
}

/// Главная проверка задачи: ни одного вида без движения, и у каждого вида оно своё.
#[test]
fn every_kind_is_alive() {
    let library = library(0);
    assert!(library.catalog.models.len() <= crate::toon::catalog::MODELS);
    every(&library, |model, id, rig| {
        let own = rig.joints.iter().any(|j| j.kind != Kind::Still);
        assert!(own || rig.body != Body::Still, "{}: стоит", model.id);
        assert!(rig.joints.len() <= MAX_JOINTS, "{}", model.id);
        let toy = matches!(rig.body, Body::Toy | Body::Jelly);
        let kinds = rig.joints.iter().map(|j| j.kind as u8);
        let kinds: std::collections::BTreeSet<_> = kinds.filter(|k| *k != 0).collect();
        assert!(
            !toy || kinds.len() >= 3,
            "{}: игрушка скучает, {kinds:?}",
            model.id
        );
        if ["prpoop", "chpoop", "prpiggy", "prbag"].contains(&model.id.as_str()) {
            for kind in [Kind::Lid, Kind::Pupil, Kind::Swing] {
                assert!(moves(rig, kind), "{}: нет {kind:?}", model.id);
            }
        }
        for (n, joint) in rig.joints.iter().enumerate() {
            let numbers = [
                joint.pivot.extend(joint.a),
                joint.axis.extend(joint.b),
                joint.c,
            ];
            assert!(
                numbers.iter().all(|v| v.is_finite()),
                "{} {n}: {joint:?}",
                model.id
            );
            // дальше `DEPTH` из `motion.wesl` шейдер не идёт
            let mut depth = 1;
            let mut up = usize::from(joint.parent);
            while up != 0 {
                assert!(up < rig.joints.len(), "{} {n}", model.id);
                depth += 1;
                up = usize::from(rig.joints[up].parent);
            }
            assert!(depth <= 5, "{} {n}", model.id);
        }
        // суставы вершин есть в таблице, а у глаз на месте и веко
        for level in 0..LEVELS {
            for (i, part) in library.parts(id, level).iter().enumerate() {
                let marks = library.marks(id, level, i);
                assert!(marks.is_empty() || marks.len() == part.points.len());
                assert!(marks.iter().all(|&m| usize::from(m) < rig.joints.len()));
            }
        }
    });
}

/// Ось сустава лежит внутри своей части или рядом: далёкая ось унесла бы деталь прочь.
#[test]
fn pivots_stay_near_their_parts() {
    let library = library(0);
    every(&library, |model, id, rig| {
        let mut bounds = vec![(Vec3::INFINITY, Vec3::NEG_INFINITY); rig.joints.len()];
        for (i, part) in library.parts(id, 0).iter().enumerate() {
            for (p, &mark) in part.points.iter().zip(library.marks(id, 0, i)) {
                let (lo, hi) = &mut bounds[usize::from(mark)];
                *lo = lo.min(Vec3::from(*p));
                *hi = hi.max(Vec3::from(*p));
            }
        }
        for (n, (joint, (lo, hi))) in rig.joints.iter().zip(bounds).enumerate().skip(1) {
            let turns = matches!(
                joint.kind,
                Kind::Spin | Kind::Swing | Kind::Jiggle | Kind::Bend | Kind::Door | Kind::Bob
            );
            if !turns || lo.x > hi.x {
                continue;
            }
            let gap = (lo - joint.pivot).max(joint.pivot - hi).max(Vec3::ZERO);
            assert!(
                gap.length() < 9.0,
                "{} {n}: {joint:?}, часть {lo}..{hi}",
                model.id
            );
        }
    });
}

/// Середина здания повторяется этажами: сустав с осью там сломал бы стыки, разрешены только огни.
#[test]
fn floors_stay_joined() {
    let library = library(0);
    every(&library, |model, id, rig| {
        for (i, part) in library.parts(id, 0).iter().enumerate() {
            if !model.stack[part.segment].repeats() {
                continue;
            }
            for &mark in library.marks(id, 0, i) {
                let kind = rig.joints[usize::from(mark)].kind;
                let calm = matches!(kind, Kind::Still | Kind::Blink | Kind::Bob | Kind::Jiggle);
                assert!(calm, "{}: {kind:?} на этаже", model.id);
            }
        }
    });
}

/// Упрощённые модели двигаются так же: у них есть суставы, и слабые машины без подробных уровней
/// тоже видят живой город.
#[test]
fn far_models_follow() {
    let near = library(0);
    let far = library(2);
    let still = std::sync::Mutex::new(Vec::new());
    every(&far, |model, _, rig| {
        if rig.body == Body::Still && rig.joints.iter().all(|j| j.kind == Kind::Still) {
            still.lock().unwrap().push(model.id.clone());
        }
    });
    let still = still.into_inner().unwrap();
    assert!(still.iter().all(|id| id == "inkprim"), "{still:?}");
    let lost = std::sync::Mutex::new(Vec::new());
    every(&near, |model, id, rig| {
        let marked =
            |level| (0..near.parts(id, level).len()).any(|i| !near.marks(id, level, i).is_empty());
        if rig.joints.len() > 1 && marked(0) && !(marked(1) && marked(2)) {
            lost.lock().unwrap().push(model.id.clone());
        }
    });
    let lost = lost.into_inner().unwrap();
    assert!(lost.len() < 6, "вдали стоят: {lost:?}");
}

/// Таблица «вид → движения» для README и для глаз: `cargo test -p di_game table -- --ignored --nocapture`.
#[test]
#[ignore = "печатает таблицу"]
fn table() {
    let library = library(0);
    let rows = std::sync::Mutex::new(std::collections::BTreeMap::new());
    every(&library, |model, _, rig| {
        let mut counts = std::collections::BTreeMap::new();
        for joint in rig.joints.iter().skip(1) {
            *counts.entry(format!("{:?}", joint.kind)).or_insert(0) += 1;
        }
        let row = format!(
            "{:?} base {} extras {} {counts:?}",
            rig.body,
            rig.base,
            rig.extras.len()
        );
        rows.lock().unwrap().insert(model.id.clone(), row);
    });
    for (id, row) in rows.into_inner().unwrap() {
        println!("{id}: {row}");
    }
}
