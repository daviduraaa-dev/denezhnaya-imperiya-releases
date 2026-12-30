use crate::buildings::Building;
use crate::country::{Country, FirmId};
use di_lang::{Phrase, phrase};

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
    pub fn message(self, country: &Country) -> Phrase {
        match self {
            Self::NoSuchPlot => phrase!("Неверный участок"),
            Self::OnWater => phrase!("На воде строить нельзя"),
            Self::FirmPlot(id) => {
                phrase!("Участок принадлежит {firm}", firm = &country.firm(id).name)
            }
            Self::StageTooLow(kind) => {
                let stage = kind.def().stage.def().name;
                phrase!(
                    "{building} может открыть компания со стадии {stage}",
                    building = kind.def().name,
                    stage
                )
            }
            Self::NeedsDeposit(kind) => phrase!(
                "{building} строится только на месторождении",
                building = kind.def().name
            ),
            Self::NotProspected => phrase!("Месторождение не разведано"),
            Self::OilNeedsWell => phrase!("Здесь нефть — нужна нефтяная вышка"),
            Self::WellNeedsOil => phrase!("Нефтяная вышка ставится только на нефть"),
            Self::NeedsForest(kind) => phrase!(
                "{building} строится только в лесу",
                building = kind.def().name
            ),
            Self::NeedsOpenLand(kind) => phrase!(
                "{building} не строят в городской застройке",
                building = kind.def().name
            ),
            Self::AlreadyYours => phrase!("Участок уже ваш"),
            Self::OneProductOnly => {
                phrase!("Несколько товаров — только у закупки и торгового зала")
            }
            Self::NoMainProduct => phrase!("Сначала выберите основной товар"),
            Self::ProductNotAllowed => phrase!("Этот товар здесь недоступен"),
            Self::OtherCategory => phrase!("Товар другой категории"),
            Self::ProductRepeated => phrase!("Этот товар уже есть в отделе"),
            Self::NoSuchUnit => phrase!("Нет отдела"),
            Self::NeedsNoSources => phrase!("Этому отделу не нужны поставки"),
            Self::TooManySources(max) => phrase!("Максимум {max} источников", max),
            Self::OnlyPurchaseBuysOutside => phrase!("Покупать на стороне может только закупка"),
            Self::NoPurchaseProduct => phrase!("Сначала выберите товар закупки"),
            Self::FirmDoesNotSell => phrase!("Эта фирма не продаёт такой товар"),
            Self::NoSuchSource => phrase!("Источник не найден"),
            Self::SelfSource => phrase!("Нельзя связать отдел с самим собой"),
            Self::AdvertiseSuppliesNothing => phrase!("Реклама не поставляет товар"),
            Self::PurchaseFromOtherBuildings => phrase!("Закупка берёт товар из других зданий"),
            Self::OnlyInsideBuilding => phrase!("Этот отдел берёт товар только внутри здания"),
            Self::AlreadyConnected => phrase!("Уже подключено"),
        }
    }
}
