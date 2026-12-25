//! Рисунки товаров и разделов (`ui/cards`): широкая карточка для шапки и уменьшенная для клетки списка.
//! Достаточно повесить [`Art`] на узел с размером.

use std::collections::HashMap;

use bevy::prelude::*;

#[derive(Component, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[require(Pickable = Pickable::IGNORE)]
#[component(immutable)]
pub struct Art {
    /// Ключ товара или раздела.
    pub name: &'static str,
    /// Для клетки списка.
    pub small: bool,
}

impl Art {
    pub fn path(self) -> String {
        let folder = if self.small { "small/" } else { "" };
        format!("ui/cards/{folder}{}.png", self.name)
    }
}

/// Рисунки открытого окна: перерисованный список берёт готовую картинку и не мигает.
#[derive(Resource, Default)]
pub struct Gallery(HashMap<Art, Handle<Image>>);

impl Gallery {
    /// Окно закрыто: память видеокарты нужнее городу.
    pub fn clear(&mut self) {
        self.0.clear();
    }
}

pub struct ArtPlugin;

impl Plugin for ArtPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Gallery>().add_observer(paint);
    }
}

fn paint(
    inserted: On<Insert<Art>>,
    arts: Query<&Art>,
    assets: Res<AssetServer>,
    mut gallery: ResMut<Gallery>,
    mut commands: Commands,
) {
    if let Ok(&art) = arts.get(inserted.entity) {
        let image = gallery.0.entry(art);
        let image = image.or_insert_with(|| assets.load(art.path())).clone();
        commands
            .entity(inserted.entity)
            .insert(ImageNode::new(image));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_product_and_section_has_both_pictures() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let sections = [
            "business", "property", "city", "news", "report", "bank", "stocks", "company",
        ];
        let products = di_core::Product::ALL.iter().map(|p| p.key());
        for name in products.chain(sections) {
            for small in [false, true] {
                let path = Art { name, small }.path();
                assert!(folder.join(&path).is_file(), "{path}");
            }
        }
    }
}
