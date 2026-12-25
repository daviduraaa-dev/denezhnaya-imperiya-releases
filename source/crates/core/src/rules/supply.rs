//! Связи отделов: дополнительные товары и поставщики.

use super::{Refusal, product_allowed};
use crate::buildings::Building;
use crate::company::{Company, Source, Unit, UnitRef};
use crate::config::{MAX_SOURCES, MAX_SOURCES_MAKE};
use crate::country::{Country, Firm, PlotId};
use crate::products::Product;
use crate::units::UnitKind;

/// Сколько поставщиков можно подключить к отделу.
pub const fn max_sources(unit: UnitKind) -> usize {
    match unit {
        UnitKind::Manufacture => MAX_SOURCES_MAKE,
        _ => MAX_SOURCES,
    }
}

/// Можно ли добавить закупке или торговому залу ещё один товар: той же категории и без повторов.
/// Сколько всего товаров помещается — [`MULTI_MAX`](crate::config::MULTI_MAX), его проверяет команда.
pub fn extra_allowed(
    country: &Country,
    unit: &Unit,
    product: Product,
    plot: Option<PlotId>,
    building: Option<Building>,
) -> Result<(), Refusal> {
    if !matches!(unit.kind, UnitKind::Purchase | UnitKind::Retail) {
        return Err(Refusal::OneProductOnly);
    }
    let main = unit.product.ok_or(Refusal::NoMainProduct)?;
    if !product_allowed(country, unit.kind, product, plot, building) {
        return Err(Refusal::ProductNotAllowed);
    }
    if product.category() != main.category() {
        return Err(Refusal::OtherCategory);
    }
    if unit.products().any(|p| p == product) {
        return Err(Refusal::ProductRepeated);
    }
    Ok(())
}

/// Можно ли подключить отделу `to` поставщика `from`.
pub fn source_allowed(
    country: &Country,
    company: &Company,
    to: UnitRef,
    from: Source,
) -> Result<(), Refusal> {
    let unit = company.unit(to).ok_or(Refusal::NoSuchUnit)?;
    if !unit.kind.needs_sources() {
        return Err(Refusal::NeedsNoSources);
    }
    let max = max_sources(unit.kind);
    if unit.sources.len() >= max {
        return Err(Refusal::TooManySources(max));
    }
    let purchase = unit.kind == UnitKind::Purchase;
    match from {
        Source::Port | Source::Firm(_) if !purchase => {
            return Err(Refusal::OnlyPurchaseBuysOutside);
        }
        Source::Port => {}
        Source::Firm(id) => {
            if unit.product.is_none() {
                return Err(Refusal::NoPurchaseProduct);
            }
            let sells = |firm: &Firm| unit.products().any(|p| firm.offer(p).is_some());
            if !country.firms.get(id.index()).is_some_and(sells) {
                return Err(Refusal::FirmDoesNotSell);
            }
        }
        Source::Unit(at) => {
            let supplier = company.unit(at).ok_or(Refusal::NoSuchSource)?;
            let inside = at.building == to.building;
            if at == to {
                return Err(Refusal::SelfSource);
            }
            if supplier.kind == UnitKind::Advertise {
                return Err(Refusal::AdvertiseSuppliesNothing);
            }
            if purchase && inside {
                return Err(Refusal::PurchaseFromOtherBuildings);
            }
            if !purchase && !inside {
                return Err(Refusal::OnlyInsideBuilding);
            }
        }
    }
    if unit.sources.contains(&from) {
        return Err(Refusal::AlreadyConnected);
    }
    Ok(())
}
