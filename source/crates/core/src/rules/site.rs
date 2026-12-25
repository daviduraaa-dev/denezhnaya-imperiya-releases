//! Участок: что на нём построить, добыть и вырастить.

use super::Refusal;
use crate::buildings::{Building, SiteNeed, Zone};
use crate::company::Company;
use crate::country::{Country, Plot, PlotId, Site};
use crate::products::{Category, Industry, Product, ProductKind, Wood};
use crate::rounding::round2;
use crate::units::UnitKind;

/// Насколько температура клетки может отличаться от любимой культурой, °C.
pub const CROP_TEMP: f64 = 8.0;
/// То же для влажности, %.
pub const CROP_HUMIDITY: f64 = 22.0;

/// Можно ли поставить здание на клетку. Строить можно везде на суше; природные условия —
/// у шахты, вышки, лесхоза и карьера. Занятость другими игроками проверяет мир.
pub fn can_build(
    country: &Country,
    company: &Company,
    plot: PlotId,
    kind: Building,
) -> Result<(), Refusal> {
    let Site { plot: p, .. } = country.site(plot).ok_or(Refusal::NoSuchPlot)?;
    let def = kind.def();
    if p.water {
        return Err(Refusal::OnWater);
    }
    if let Some(firm) = p.firm {
        return Err(Refusal::FirmPlot(firm));
    }
    if company.stage < def.stage {
        return Err(Refusal::StageTooLow(kind));
    }
    match def.needs {
        Some(SiteNeed::Deposit) => {
            let deposit = p.deposit.ok_or(Refusal::NeedsDeposit(kind))?;
            if !company.knows(country, deposit) {
                return Err(Refusal::NotProspected);
            }
            let oil = country.deposit(deposit).resource == Product::Crude;
            match (oil, kind == Building::OilWell) {
                (true, false) => return Err(Refusal::OilNeedsWell),
                (false, true) => return Err(Refusal::WellNeedsOil),
                _ => {}
            }
        }
        Some(SiteNeed::Forest) if p.zone != Zone::Forest => {
            return Err(Refusal::NeedsForest(kind));
        }
        Some(SiteNeed::Open) if p.zone.def().urban => {
            return Err(Refusal::NeedsOpenLand(kind));
        }
        _ => {}
    }
    if company
        .buildings
        .iter()
        .any(|b| b.plot == plot && !b.stored)
    {
        return Err(Refusal::AlreadyYours);
    }
    Ok(())
}

/// Может ли отдел работать с товаром. `plot` уточняет недра и климат, `building` — вид здания:
/// без них проверяется только сам отдел.
pub fn product_allowed(
    country: &Country,
    unit: UnitKind,
    product: Product,
    plot: Option<PlotId>,
    building: Option<Building>,
) -> bool {
    let def = product.def();
    if let Some(products) = unit.def().products {
        let site = plot.and_then(|plot| country.site(plot));
        return products.contains(&product)
            && site.is_none_or(|site| match unit {
                UnitKind::Mining => {
                    let deposit = site.plot.deposit;
                    deposit.is_some_and(|id| country.deposit(id).resource == product)
                }
                UnitKind::Quarrying => quarry_products(site.plot).contains(&product),
                UnitKind::Crop => crop_suitable(product, site.plot),
                _ => true,
            });
    }
    match unit {
        // новые товары делают на своих заводах, остальные — на обычной фабрике
        UnitKind::Manufacture => {
            let plant = def.plant;
            plant.is_some() && (building.is_none() || building == plant)
        }
        UnitKind::Retail | UnitKind::Advertise => {
            def.kind == ProductKind::Final && building.is_none_or(|b| shop_sells(b, product))
        }
        // у исследований не товар, а отрасль
        UnitKind::Research => false,
        _ => true,
    }
}

/// Заправка продаёт только топливо, автосалон — машины, аптека — лекарства; другие магазины — всё остальное.
fn shop_sells(shop: Building, product: Product) -> bool {
    let category = product.category();
    if let Some(only) = shop.def().sells {
        return category == only;
    }
    let special = matches!(
        category,
        Category::Fuel | Category::Industry(Industry::Auto)
    );
    !special && (shop == Building::Pharmacy) == product.def().pharmacy
}

/// Что можно копать в карьере: глину везде, песок у воды, известняк в холмах.
/// Последний — самый ценный, его берёт шаблон «Карьер».
pub fn quarry_products(plot: &Plot) -> Vec<Product> {
    let mut list = vec![Product::Clay];
    if plot.shore || plot.zone == Zone::Coast {
        list.push(Product::Sand);
    }
    if plot.zone == Zone::Hills {
        list.push(Product::Limestone);
    }
    list
}

/// Порода леса: зависит от температуры клетки.
pub fn wood_of(plot: &Plot) -> Wood {
    let temp = f64::from(plot.temp);
    let mut woods = Wood::ALL.iter().copied();
    woods
        .find(|wood| temp <= wood.def().max_temp)
        .unwrap_or(Wood::Mahogany)
}

/// Растёт ли культура в климате клетки: тёплые не растут на севере, влаголюбивые — в засуху.
pub fn crop_suitable(product: Product, plot: &Plot) -> bool {
    product.def().grow.is_none_or(|best| {
        (f64::from(plot.temp) - best.temp).abs() <= CROP_TEMP
            && (f64::from(plot.humidity) - best.humidity).abs() <= CROP_HUMIDITY
    })
}

/// Урожай на клетке: плодородие, температура и влажность против любимых культурой.
/// 1.0 — норма, лучшая земля даёт до 1.2.
pub fn crop_yield(product: Product, plot: &Plot) -> f64 {
    let Some(best) = product.def().grow else {
        return 1.0;
    };
    let soil = 0.4 + 0.8 * f64::from(plot.fertility) / 100.0;
    let heat = (1.0 - (f64::from(plot.temp) - best.temp).abs() / 15.0).max(0.2);
    let wet = (1.0 - (f64::from(plot.humidity) - best.humidity).abs() / 50.0).max(0.3);
    round2(soil * heat * wet)
}
