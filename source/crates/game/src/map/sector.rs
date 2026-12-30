//! Отрасли для фильтра готовых предприятий и зданий (ветка `work/map-and-design`,
//! `city/map/sector.rs`). Один бизнес может относиться сразу к нескольким отраслям; у
//! универсальной фабрики отрасль решает продукция шаблона.

use di_core::{Building, Product, UnitKind, templates::Template, templates::TemplateGoods};
use di_lang::Key;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Sector {
    #[default]
    All,
    Shops,
    Industry,
    Transport,
    Health,
    Farming,
    Resources,
    Estate,
    Science,
    Finance,
}

impl Sector {
    pub const LIST: &[(Self, Key)] = &[
        (Self::All, Key("Все отрасли")),
        (Self::Shops, Key("Магазины")),
        (Self::Industry, Key("Промышленность")),
        (Self::Transport, Key("Транспорт")),
        (Self::Health, Key("Медицина")),
        (Self::Farming, Key("Фермерство")),
        (Self::Resources, Key("Добыча и лес")),
        (Self::Estate, Key("Недвижимость")),
        (Self::Science, Key("Наука")),
        (Self::Finance, Key("Финансы")),
    ];

    /// Подходит ли здание (и шаблон, если строится готовое предприятие).
    pub fn matches(self, kind: Building, template: Option<&Template>) -> bool {
        use Building::*;
        match self {
            Self::All => true,
            Self::Shops => matches!(kind, Store | Pharmacy | GasStation | CarShop | Mall),
            Self::Industry => kind.def().units.contains(&UnitKind::Manufacture),
            Self::Transport => matches!(kind, Logistics | CarPlant | GasStation | CarShop),
            Self::Health => {
                matches!(kind, Pharmacy | Clinic)
                    || template.is_some_and(|t| {
                        t.units.iter().any(|u| {
                            matches!(
                                u.goods,
                                TemplateGoods::Goods(
                                    Product::Drugs | Product::MedEquip | Product::Herbs
                                )
                            )
                        })
                    })
            }
            Self::Farming => kind == Farm,
            Self::Resources => matches!(kind, Mine | OilWell | Quarry | Forestry),
            Self::Estate => kind.def().property.is_some(),
            Self::Science => kind == Academy,
            Self::Finance => kind == Bank,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use di_core::templates::TEMPLATES;

    #[test]
    fn every_plan_has_an_industry_and_cross_listings_use_real_goods() {
        let templates = TEMPLATES.iter().map(|t| (t.building, Some(t)));
        let buildings = Building::ALL.iter().map(|&k| (k, None));
        for (kind, template) in templates.chain(buildings) {
            assert!(Sector::All.matches(kind, template));
            assert!(
                Sector::LIST[1..]
                    .iter()
                    .any(|(s, _)| s.matches(kind, template)),
                "{}",
                kind.def().name
            );
        }
        assert!(Sector::Health.matches(Building::Pharmacy, None));
        assert!(Sector::Shops.matches(Building::Pharmacy, None));
        let medical: Vec<_> = TEMPLATES
            .iter()
            .filter(|t| Sector::Health.matches(t.building, Some(t)))
            .map(|t| t.key)
            .collect();
        assert_eq!(
            medical,
            ["farm_herbs", "pharma_plant", "medequip_plant", "pharmacy"]
        );
        assert!(Sector::Transport.matches(Building::Logistics, None));
        assert!(!Sector::Industry.matches(Building::Pharmacy, None));
    }
}
