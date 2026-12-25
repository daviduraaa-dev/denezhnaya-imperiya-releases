//! Склад и формулы рынка: проверки из `server/Tests.lua`.

use di_core::Product;
use di_core::company::{Lot, Stock};
use di_core::market::{Seller, attractiveness, split_demand};

fn lot(amount: f64, quality: f64, generation: Option<f64>) -> Lot {
    Lot {
        amount,
        quality,
        generation,
    }
}

#[test]
fn cheaper_and_better_goods_attract_more() {
    assert!(attractiveness(15.0, 50.0, 0.0, 18.0) > attractiveness(25.0, 50.0, 0.0, 18.0));
    assert!(attractiveness(18.0, 70.0, 0.0, 18.0) > attractiveness(18.0, 30.0, 0.0, 18.0));
    assert_eq!(attractiveness(0.0, 50.0, 0.0, 18.0), 0.0);
}

#[test]
fn demand_is_split_by_attractiveness_and_capped() {
    let seller = |cap| Seller {
        attractiveness: 1.0,
        cap,
    };
    let sold = split_demand(1000.0, &[seller(f64::INFINITY), seller(100.0)], 1.5);
    assert_eq!(sold, [285.0, 100.0]);
}

#[test]
fn stock_averages_quality_and_never_goes_below_zero() {
    let mut stock = Stock::default();
    stock.add(Product::Wheat, lot(100.0, 40.0, None));
    stock.add(Product::Wheat, lot(100.0, 60.0, None));
    assert_eq!(stock.get(Product::Wheat), Some(&lot(200.0, 50.0, None)));
    assert_eq!(stock.take(Product::Wheat, 250.0), lot(200.0, 50.0, None));
    assert_eq!(stock.amount(Product::Wheat), 0.0);
    assert_eq!(stock.take(Product::Wheat, 1.0), Lot::default());
}

#[test]
fn stock_averages_generation() {
    let mut stock = Stock::default();
    stock.add(Product::Phone, lot(10.0, 60.0, Some(2.0)));
    stock.add(Product::Phone, lot(10.0, 60.0, Some(6.0)));
    assert_eq!(stock.take(Product::Phone, 5.0), lot(5.0, 60.0, Some(4.0)));
}
