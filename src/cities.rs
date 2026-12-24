//! 省市联动数据：与原前端共用同一份 cities.json（编译期嵌入）。

use serde::Deserialize;
use std::collections::HashMap;
use std::sync::OnceLock;

const CITIES_JSON: &str = include_str!("../data/cities.json");
const PINYIN_JSON: &str = include_str!("../data/pinyin-initials.json");

#[derive(Debug, Deserialize)]
struct CitiesFile {
    provinces: Vec<ProvinceNode>,
}

#[derive(Debug, Deserialize)]
struct ProvinceNode {
    name: String,
    cities: Vec<CityNode>,
}

#[derive(Debug, Deserialize)]
struct CityNode {
    name: String,
    lat: f64,
    lon: f64,
}

#[derive(Debug, Clone)]
pub struct CitySearchItem {
    pub name: String,
    pub province: String,
    pub initials: String,
}

struct CityTable {
    provinces: Vec<String>,
    cities_by_province: HashMap<String, Vec<String>>,
    coords: HashMap<String, (f64, f64)>,
    province_of: HashMap<String, String>,
    search: Vec<CitySearchItem>,
}

fn table() -> &'static CityTable {
    static TABLE: OnceLock<CityTable> = OnceLock::new();
    TABLE.get_or_init(|| {
        let file: CitiesFile = serde_json::from_str(CITIES_JSON).expect("cities.json 解析失败");
        let initials: HashMap<String, String> =
            serde_json::from_str(PINYIN_JSON).unwrap_or_default();
        let mut provinces = Vec::new();
        let mut cities_by_province = HashMap::new();
        let mut coords = HashMap::new();
        let mut province_of = HashMap::new();
        let mut search = Vec::new();
        for p in file.provinces {
            let mut names = Vec::new();
            for c in p.cities {
                let mut ini = String::new();
                for ch in c.name.chars() {
                    ini.push_str(initials.get(&ch.to_string()).map(String::as_str).unwrap_or(&ch.to_string()));
                }
                names.push(c.name.clone());
                coords.insert(c.name.clone(), (c.lat, c.lon));
                province_of.insert(c.name.clone(), p.name.clone());
                search.push(CitySearchItem {
                    name: c.name,
                    province: p.name.clone(),
                    initials: ini.to_lowercase(),
                });
            }
            cities_by_province.insert(p.name.clone(), names);
            provinces.push(p.name);
        }
        CityTable { provinces, cities_by_province, coords, province_of, search }
    })
}

pub fn provinces() -> &'static [String] {
    &table().provinces
}

pub fn cities_of(province: &str) -> &'static [String] {
    table().cities_by_province.get(province).map(Vec::as_slice).unwrap_or(&[])
}

pub fn coords(city: &str) -> Option<(f64, f64)> {
    table().coords.get(city).copied()
}

pub fn province_of(city: &str) -> String {
    table()
        .province_of
        .get(city)
        .cloned()
        .unwrap_or_else(|| table().provinces.first().cloned().unwrap_or_default())
}

/// 支持中文名、拼音首字母、省份名模糊匹配。
pub fn search(keyword: &str) -> Vec<&'static CitySearchItem> {
    let q = keyword.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    table()
        .search
        .iter()
        .filter(|c| c.name.contains(&q) || c.initials.starts_with(&q) || c.province.contains(&q))
        .take(40)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn covers_all_provinces_and_cities() {
        assert!(provinces().len() >= 34);
        assert!(table().coords.len() >= 380);
        assert_eq!(coords("南昌"), Some((28.676493, 115.892151)));
    }

    #[test]
    fn pinyin_search_works() {
        let hits = search("xsbn");
        assert!(hits.iter().any(|c| c.name == "西双版纳"));
    }
}
