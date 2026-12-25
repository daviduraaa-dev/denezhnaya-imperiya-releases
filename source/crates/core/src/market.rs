//! Формулы рынка: привлекательность предложения, деление спроса, оптовая цена.

/// Продавец товара в городе.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seller {
    pub attractiveness: f64,
    /// Больше этого за день не продаст.
    pub cap: f64,
}

/// Привлекательность предложения: качество, бренд и цена относительно рыночной.
pub fn attractiveness(price: f64, quality: f64, brand: f64, base_price: f64) -> f64 {
    if price <= 0.0 {
        return 0.0;
    }
    let cheapness = base_price / price;
    (quality.max(1.0) / 50.0).powf(0.8) * (1.0 + brand / 50.0) * (cheapness * cheapness)
}

/// Сколько продаст каждый продавец. `no_buy` — вес покупателей, которые ничего не купят.
/// Спрос сверх `cap` продавца к другим не переходит.
pub fn split_demand(demand: f64, sellers: &[Seller], no_buy: f64) -> Vec<f64> {
    let total = sellers.iter().fold(no_buy, |sum, s| sum + s.attractiveness);
    let sold = |s: &Seller| {
        if total > 0.0 {
            s.cap.min((demand * s.attractiveness / total).floor())
        } else {
            0.0
        }
    };
    sellers.iter().map(sold).collect()
}

/// Оптовая цена единицы.
pub fn wholesale_price(base_price: f64, quality: f64, rate: f64) -> f64 {
    base_price * rate * (quality.max(1.0) / 50.0).sqrt()
}
