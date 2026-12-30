//! Макет здания при выборе вида: полупрозрачная модель прямо на клетке, застройка участка на это
//! время скрыта (`showPreview`). Макет показывает косметику игрока — как здание увидят все.

use bevy::{
    light::NotShadowCaster,
    prelude::*,
    tasks::{AsyncComputeTaskPool, Task, futures::check_ready},
};
use di_core::PlotId;

use super::{
    MapView,
    panel::{Act, Panel, Picker},
};
use crate::city::{
    CityAssets, GameCountry, HiddenLot, TryOn, chunk, plan::PlayerBuilding, simulation::Current,
    stream::ActiveCity, surface::CityMaterials,
};

/// В Roblox детали макета не плотнее прозрачности 0,3.
const ALPHA: f32 = 0.7;

pub struct PreviewPlugin;

impl Plugin for PreviewPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (try_on, mockup.run_if(resource_exists::<ActiveCity>)).after(super::MapSystems),
        );
    }
}

/// Примерка оформления — само здание, живое и с контуром, а не макет.
fn try_on(map: Res<MapView>, panel: Res<Panel>, mut shown: ResMut<TryOn>) {
    let plot = map.selected.filter(|_| map.active);
    let look = plot.zip(panel.fitting.map(|f| f.look));
    shown.set_if_neq(TryOn(look));
}

#[derive(Component)]
struct Mockup;

#[derive(Default)]
struct Wanted {
    shown: Option<(PlotId, Picker)>,
    task: Option<Task<Option<(Mesh, bevy::camera::primitives::Aabb)>>>,
    at: Vec3,
}

/// Выбор вида изменился — собрать новый макет в фоне; готовый поставить на клетку.
#[allow(clippy::too_many_arguments)]
fn mockup(
    mut commands: Commands,
    map: Res<MapView>,
    panel: Res<Panel>,
    active: Res<ActiveCity>,
    country: Res<GameCountry>,
    current: Res<Current>,
    assets: Res<CityAssets>,
    mut hidden: ResMut<HiddenLot>,
    old: Query<Entity, With<Mockup>>,
    materials: Res<CityMaterials>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut wanted: Local<Wanted>,
) {
    let next = map
        .selected
        .filter(|_| map.active)
        .zip(panel.picker.clone());
    if next == wanted.shown {
        if let Some(done) = wanted.task.as_mut().and_then(check_ready) {
            wanted.task = None;
            if let Some((mesh, aabb)) = done {
                commands.spawn((
                    Mockup,
                    Mesh3d(meshes.add(mesh)),
                    MeshMaterial3d(materials.clear.clone()),
                    aabb,
                    NotShadowCaster,
                    Transform::from_translation(wanted.at),
                ));
            }
        }
        return;
    }
    for entity in &old {
        commands.entity(entity).despawn();
    }
    wanted.task = None;
    hidden.set_if_neq(HiddenLot(next.as_ref().map(|(plot, _)| *plot)));
    wanted.shown = next.clone();
    let (Some((plot, picker)), Some(snapshot)) = (next, &current.0) else {
        return;
    };
    let Some(at) = super::plot_center(&country.0, plot) else {
        return;
    };
    let game = &snapshot.game;
    let look = &game.looks.0[picker.kind.index()];
    let floors = match picker.act {
        Act::SetStyle(id) => game.company().building(id).map_or(1, |b| b.floors),
        _ => picker.floors,
    };
    let building = PlayerBuilding {
        plot,
        kind: picker.kind,
        floors,
        style: assets
            .catalog
            .for_building(picker.kind.key())
            .get(usize::from(picker.index))
            .cloned(),
        skin: look.skin,
        decor: look.decor,
        label: game.company().name.clone().to_string(),
    };
    let library = active.library.clone();
    wanted.at = at;
    wanted.task = Some(AsyncComputeTaskPool::get().spawn(async move {
        let (items, _) = building.items(&library.catalog, at);
        chunk::mockup(&library, &items, -at, ALPHA)
    }));
}
