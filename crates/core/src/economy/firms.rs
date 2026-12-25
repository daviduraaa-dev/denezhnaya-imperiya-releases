//! NPC-фирмы: оптовые склады и живые цены.
//!
//! Предложения и полки всех фирм лежат подряд в двух плотных массивах, в порядке фирм.

use std::ops::Range;

use crate::country::{CityId, Country, FirmId, Offer, Shelf};
use crate::products::Product;
use crate::random::Random;
use crate::research::{generation_effects, generation_line, npc_generation};

/// Живая цена товара.
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Price {
    pub now: f64,
    /// Обычная цена: растёт с поколением товара, к ней возвращается рынок.
    pub base: f64,
    /// Поколение; 0 и у товаров без поколений.
    pub generation: u32,
}

impl Price {
    const fn new(base: f64) -> Self {
        Self {
            now: base,
            base,
            generation: 0,
        }
    }

    /// Новое поколение меняет и цену.
    fn renew(&mut self, product: Product, day: u32, salt: u32) {
        let new = npc_generation(product, f64::from(day), salt);
        if new != self.generation {
            let price = |g: u32| generation_effects(product, f64::from(g)).price;
            let ratio = price(new) / price(self.generation);
            self.generation = new;
            self.base *= ratio;
            self.now *= ratio;
        }
    }

    fn keep_within(&mut self, min: f64, max: f64) {
        self.now = self.now.clamp(self.base * min, self.base * max);
    }
}

/// Оптовый товар фирмы.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct Wholesale {
    pub product: Product,
    pub quality: f64,
    pub price: Price,
    /// Делает в день.
    pub per_day: f64,
    pub stock: f64,
}

impl Wholesale {
    fn new(offer: &Offer) -> Self {
        Self {
            product: offer.product,
            quality: offer.quality,
            price: Price::new(offer.price),
            per_day: offer.per_day,
            stock: offer.per_day * 2.0,
        }
    }

    /// Больше на складе не помещается.
    pub fn max(&self) -> f64 {
        self.per_day * 5.0
    }
}

/// Товар на полке NPC-магазина.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct Retail {
    pub product: Product,
    pub quality: f64,
    pub brand: f64,
    pub price: Price,
    /// Доля спроса города в последний день, когда рядом торговали компании, и в первый такой день.
    pub share: Option<f64>,
    pub start_share: Option<f64>,
}

impl Retail {
    fn new(shelf: &Shelf) -> Self {
        Self {
            product: shelf.product,
            quality: shelf.quality,
            brand: shelf.brand,
            price: Price::new(shelf.price),
            share: None,
            start_share: None,
        }
    }

    fn end_day(&mut self, rng: &mut Random) {
        if let Some(share) = self.share {
            let start = *self.start_share.get_or_insert(share);
            if share < start * 0.6 {
                self.price.now *= 0.99; // теряем покупателей — снижаем цену
            } else {
                self.price.now += (self.price.base - self.price.now) * 0.05;
            }
        }
        self.price.now *= 1.0 + (rng.number() - 0.5) * 0.01;
        self.price.keep_within(0.75, 1.3);
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq)]
pub struct Firms {
    pub offers: Vec<Wholesale>,
    pub shelves: Vec<Retail>,
    /// Где в массивах начинаются товары фирмы; последнее число — конец массива.
    offer_starts: Vec<u32>,
    shelf_starts: Vec<u32>,
    /// Сдвиг поколений фирмы: на рынке есть и отстающие, и передовые.
    salts: Vec<u32>,
    /// Номера полок по рынкам «город × товар», внутри рынка — в порядке фирм.
    by_market: Vec<u32>,
    market_starts: Vec<u32>,
}

/// Номер рынка «город × товар».
pub(super) fn market(city: CityId, product: Product) -> usize {
    city.index() * Product::COUNT + product.index()
}

/// Начала групп по их размерам и конец последней.
fn starts(sizes: impl Iterator<Item = usize>) -> Vec<u32> {
    let ends = sizes.scan(0, |end, size| {
        *end += size as u32;
        Some(*end)
    });
    std::iter::once(0).chain(ends).collect()
}

fn part(starts: &[u32], i: usize) -> Range<usize> {
    starts[i] as usize..starts[i + 1] as usize
}

impl Firms {
    pub fn new(country: &Country) -> Self {
        let firms = &country.firms;
        let shelves = firms
            .iter()
            .flat_map(|f| f.retail.iter().map(|s| (f.city, s)));
        let markets: Vec<_> = shelves.map(|(city, s)| market(city, s.product)).collect();
        let mut sizes = vec![0; country.cities.len() * Product::COUNT];
        for &market in &markets {
            sizes[market] += 1;
        }
        let mut by_market: Vec<_> = (0..markets.len() as u32).collect();
        by_market.sort_by_key(|&shelf| markets[shelf as usize]);
        let salt = |key: &str| (1..).zip(key.bytes()).map(|(i, b)| i * u32::from(b)).sum();
        let offers = firms.iter().flat_map(|f| &f.offers);
        let shelves = firms.iter().flat_map(|f| &f.retail);
        Self {
            offers: offers.map(Wholesale::new).collect(),
            shelves: shelves.map(Retail::new).collect(),
            offer_starts: starts(firms.iter().map(|f| f.offers.len())),
            shelf_starts: starts(firms.iter().map(|f| f.retail.len())),
            salts: firms.iter().map(|f| salt(&f.key)).collect(),
            by_market,
            market_starts: starts(sizes.into_iter()),
        }
    }

    pub fn offers_of(&self, firm: FirmId) -> &[Wholesale] {
        &self.offers[part(&self.offer_starts, firm.index())]
    }

    pub fn shelves_of(&self, firm: FirmId) -> &[Retail] {
        &self.shelves[part(&self.shelf_starts, firm.index())]
    }

    /// Место предложения фирмы в [`Firms::offers`].
    pub fn offer_index(&self, firm: FirmId, product: Product) -> Option<usize> {
        let found = self
            .offers_of(firm)
            .iter()
            .position(|o| o.product == product);
        Some(self.offer_starts[firm.index()] as usize + found?)
    }

    /// Места полок с этим товаром в городе в [`Firms::shelves`].
    pub fn shelves_in(&self, city: CityId, product: Product) -> &[u32] {
        &self.by_market[part(&self.market_starts, market(city, product))]
    }

    /// Утро: поколения товаров идут за днём мира, склады пополняются.
    pub fn begin_day(&mut self, day: u32) {
        for (firm, &salt) in self.salts.iter().enumerate() {
            for offer in &mut self.offers[part(&self.offer_starts, firm)] {
                offer.price.renew(offer.product, day, salt);
                offer.stock = (offer.stock + offer.per_day).min(offer.max());
            }
            for shelf in &mut self.shelves[part(&self.shelf_starts, firm)] {
                shelf.price.renew(shelf.product, day, salt);
            }
        }
    }

    /// Вечер: цены отвечают на остаток склада и на потерю доли рынка. `random` — генератор фирмы.
    pub fn end_day(&mut self, random: impl Fn(FirmId) -> Random) {
        for offer in &mut self.offers {
            let fill = offer.stock / offer.max();
            if fill > 0.8 {
                offer.price.now *= 0.98;
            } else if fill < 0.2 {
                offer.price.now *= 1.02;
            }
            offer.price.keep_within(0.7, 1.4);
        }
        for firm in 0..self.salts.len() {
            let shelves = part(&self.shelf_starts, firm);
            if !shelves.is_empty() {
                let mut rng = random(FirmId(firm as u16));
                for shelf in &mut self.shelves[shelves] {
                    shelf.end_day(&mut rng);
                }
            }
        }
    }
}

/// Поколение партии: есть только у товаров с линией поколений.
pub(super) fn lot_generation(product: Product, generation: u32) -> Option<f64> {
    generation_line(product).map(|_| f64::from(generation))
}

impl Firms {
    /// Индексы статичны для данной версии карты. Не принимаем чужие смещения полок и складов.
    pub(crate) fn matches_country(&self, country: &Country) -> bool {
        let expected = Self::new(country);
        self.offer_starts == expected.offer_starts
            && self.shelf_starts == expected.shelf_starts
            && self.salts == expected.salts
            && self.by_market == expected.by_market
            && self.market_starts == expected.market_starts
            && self.offers.len() == expected.offers.len()
            && self.shelves.len() == expected.shelves.len()
    }
}
