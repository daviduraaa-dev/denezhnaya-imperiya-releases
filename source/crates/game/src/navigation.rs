//! Переходы между меню и партией. «В меню» сначала сохраняет партию и ждёт подтверждения
//! записи, затем закрывает поток экономики, выгружает город и снова читает ячейки.
use crate::{
    city::{
        GameCountry, HiddenLot, PlayerBuildings,
        simulation::{Current, SaveState, Session},
        stream::{ActiveCity, CityStage},
    },
    display::Vsync,
    map::{MapView, panel::Panel},
};
use bevy::{prelude::*, window::PrimaryWindow};
use di_game::lobby::{self, Lobby, Play, Preferences};
use di_lang::tr;

pub struct NavigationPlugin;

impl Plugin for NavigationPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (
                load_catalog
                    .run_if(resource_exists::<Lobby>)
                    .run_if(resource_exists::<GameCountry>),
                apply_display.run_if(resource_changed::<Preferences>),
            ),
        )
        .add_systems(PostUpdate, record_vsync.run_if(resource_exists::<Session>))
        // в самом конце кадра: раньше город исчезал, пока людям и машинам ещё меняли вид, и игра падала
        .add_systems(Last, finish.run_if(resource_exists::<SaveState>));
    }
}

fn load_catalog(commands: Commands, mut menu: ResMut<Lobby>, country: Res<GameCountry>) {
    if menu.bypass_change_detection().due_scan() {
        lobby::scan(commands, country.0.clone());
    }
}

fn apply_display(prefs: Res<Preferences>, mut vsync: ResMut<Vsync>, menu: Option<Res<Lobby>>) {
    if menu.is_some() {
        vsync.set_if_neq(Vsync(prefs.vsync && Vsync::from_args().0));
    }
}

/// F2 в партии переключает синхронизацию — выбор запоминается и для меню.
fn record_vsync(
    keys: Res<ButtonInput<KeyCode>>,
    vsync: Res<Vsync>,
    mut prefs: ResMut<Preferences>,
) {
    if keys.just_pressed(KeyCode::F2) {
        prefs.vsync = vsync.0;
        if let Err(e) = prefs.save() {
            warn!("Не удалось записать настройки экрана. {e}");
        }
    }
}

/// Запись подтверждена (или партия не открылась): закрыть партию и открыть меню.
#[allow(clippy::too_many_arguments)]
fn finish(
    mut commands: Commands,
    mut save: ResMut<SaveState>,
    mut current: ResMut<Current>,
    mut buildings: ResMut<PlayerBuildings>,
    mut map: ResMut<MapView>,
    mut panel: ResMut<Panel>,
    mut hidden: ResMut<HiddenLot>,
    active: Option<Res<ActiveCity>>,
    prefs: Res<Preferences>,
    mut stage: ResMut<NextState<CityStage>>,
    mut window: Single<&mut Window, With<PrimaryWindow>>,
) {
    if !save.close {
        return;
    }
    let mut menu = Lobby::menu(*prefs);
    if !save.returning {
        menu.error(save.info.clone());
    }
    *save = SaveState::default();
    window.title = tr!("Денежная империя");
    if let Some(active) = active {
        commands.entity(active.root).despawn();
        commands.remove_resource::<ActiveCity>();
    }
    // поток экономики завершается вместе с сессией
    commands.remove_resource::<Session>();
    commands.remove_resource::<Play>();
    commands.insert_resource(menu);
    current.0 = None;
    buildings.0.clear();
    map.reset();
    *panel = Panel::default();
    hidden.0 = None;
    stage.set(CityStage::Loading);
}
