use crate::buildings::Building;
use crate::country::{Country, FirmId};

/// Почему действие запрещено.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    // участок
    NoSuchPlot,
    OnWater,
    FirmPlot(FirmId),
    StageTooLow(Building),
    NeedsDeposit(Building),
    NotProspected,
    OilNeedsWell,
    WellNeedsOil,
    NeedsForest(Building),
    NeedsOpenLand(Building),
    AlreadyYours,
    // дополнительный товар отдела
    OneProductOnly,
    NoMainProduct,
    ProductNotAllowed,
    OtherCategory,
    ProductRepeated,
    // поставщик отдела
    NoSuchUnit,
    NeedsNoSources,
    TooManySources(usize),
    OnlyPurchaseBuysOutside,
    NoPurchaseProduct,
    FirmDoesNotSell,
    NoSuchSource,
    SelfSource,
    AdvertiseSuppliesNothing,
    PurchaseFromOtherBuildings,
    OnlyInsideBuilding,
    AlreadyConnected,
}

impl Refusal {
    /// Объяснение для игрока.
    pub fn message(self, country: &Country) -> String {
        let named = |kind: Building, text: &str| format!("{} {text}", kind.def().name);
        match self {
            Self::NoSuchPlot => "Неверный участок".into(),
            Self::OnWater => "На воде строить нельзя".into(),
            Self::FirmPlot(id) => format!("Участок принадлежит {}", country.firm(id).name),
            Self::StageTooLow(kind) => {
                let stage = kind.def().stage.def().name;
                named(kind, &format!("может открыть компания со стадии {stage}"))
            }
            Self::NeedsDeposit(kind) => named(kind, "строится только на месторождении"),
            Self::NotProspected => "Месторождение не разведано".into(),
            Self::OilNeedsWell => "Здесь нефть — нужна нефтяная вышка".into(),
            Self::WellNeedsOil => "Нефтяная вышка ставится только на нефть".into(),
            Self::NeedsForest(kind) => named(kind, "строится только в лесу"),
            Self::NeedsOpenLand(kind) => named(kind, "не строят в городской застройке"),
            Self::AlreadyYours => "Участок уже ваш".into(),
            Self::OneProductOnly => "Несколько товаров — только у закупки и торгового зала".into(),
            Self::NoMainProduct => "Сначала выберите основной товар".into(),
            Self::ProductNotAllowed => "Этот товар здесь недоступен".into(),
            Self::OtherCategory => "Товар другой категории".into(),
            Self::ProductRepeated => "Этот товар уже есть в отделе".into(),
            Self::NoSuchUnit => "Нет отдела".into(),
            Self::NeedsNoSources => "Этому отделу не нужны поставки".into(),
            Self::TooManySources(max) => format!("Максимум {max} источников"),
            Self::OnlyPurchaseBuysOutside => "Покупать на стороне может только закупка".into(),
            Self::NoPurchaseProduct => "Сначала выберите товар закупки".into(),
            Self::FirmDoesNotSell => "Эта фирма не продаёт такой товар".into(),
            Self::NoSuchSource => "Источник не найден".into(),
            Self::SelfSource => "Нельзя связать отдел с самим собой".into(),
            Self::AdvertiseSuppliesNothing => "Реклама не поставляет товар".into(),
            Self::PurchaseFromOtherBuildings => "Закупка берёт товар из других зданий".into(),
            Self::OnlyInsideBuilding => "Этот отдел берёт товар только внутри здания".into(),
            Self::AlreadyConnected => "Уже подключено".into(),
        }
    }
}
