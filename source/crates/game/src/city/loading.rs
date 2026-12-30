//! Экран загрузки города: закрывает мир, пока строится новый.

use bevy::prelude::*;
use di_lang::{Key, tr};

use super::{
    GameCountry,
    stream::{ActiveCity, CityStage},
};

pub struct LoadingPlugin;

impl Plugin for LoadingPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(CityStage::Loading), open)
            .add_systems(OnExit(CityStage::Loading), close)
            .add_systems(Update, update.run_if(in_state(CityStage::Loading)));
    }
}

#[derive(Component)]
struct Screen;

#[derive(Component)]
struct Title;

#[derive(Component)]
struct Bar;

/// Советы из `Loader.lua` и экрана входа исходной игры.
const TIPS: [Key; 9] = [
    Key("Свои стройматериалы дешевле покупных."),
    Key("Платите выше средней по городу — растёт квалификация и качество."),
    Key("Разведка находит скрытые месторождения вне жилой застройки."),
    Key("В других городах другие цены — возите товар туда, где дороже."),
    Key("Следите за прибылью в «Сводках», чтобы не уйти в минус."),
    Key("Отдел «Исследования» поднимает технологии всей отрасли."),
    Key("Ставьте ферму на плодородной земле — слой «Почва» на карте."),
    Key("Магазины в центре города видят больше покупателей."),
    Key("Люди переезжают туда, где есть работа и хорошая медицина."),
];

fn open(mut commands: Commands, assets: Res<AssetServer>, time: Res<Time<Real>>) {
    let bold = assets.load("fonts/FiraSans-Bold.ttf");
    let tip = TIPS[time.elapsed().subsec_millis() as usize % TIPS.len()];
    commands.spawn((
        Screen,
        Node {
            position_type: PositionType::Absolute,
            width: percent(100),
            height: percent(100),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            row_gap: px(24),
            ..default()
        },
        BackgroundColor(Color::srgb_u8(16, 24, 48)),
        GlobalZIndex(1000),
        children![
            (
                Title,
                Text::new(tr!("Денежная империя")),
                TextFont::from_font_size(40.0).with_font(bold.clone()),
            ),
            (
                Node {
                    width: px(420),
                    height: px(18),
                    padding: UiRect::all(px(3)),
                    border_radius: BorderRadius::all(px(9)),
                    ..default()
                },
                BackgroundColor(Color::srgb_u8(8, 12, 26)),
                children![(
                    Bar,
                    Node {
                        width: percent(0),
                        height: percent(100),
                        border_radius: BorderRadius::all(px(6)),
                        ..default()
                    },
                    BackgroundColor(Color::srgb_u8(70, 150, 255)),
                )],
            ),
            (
                Text::new(tr!("Совет: {tip}", tip)),
                TextFont::from_font_size(20.0).with_font(bold),
                TextColor(Color::srgb_u8(170, 190, 220)),
            ),
        ],
    ));
}

fn close(mut commands: Commands, screen: Single<Entity, With<Screen>>) {
    commands.entity(*screen).despawn();
}

fn update(
    active: Option<Res<ActiveCity>>,
    country: Option<Res<GameCountry>>,
    mut title: Single<&mut Text, With<Title>>,
    mut bar: Single<&mut Node, With<Bar>>,
) {
    let (Some(active), Some(country)) = (active, country) else {
        return;
    };
    if active.is_added() {
        title.0 = country.0.city(active.id).name.clone().to_string();
    }
    let (done, total) = active.progress;
    let width = percent(100.0 * done as f32 / total.max(1) as f32);
    if bar.width != width {
        bar.width = width;
    }
}
