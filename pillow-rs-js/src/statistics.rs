use crate::Image;
use crate::values::*;
use wasm_bindgen::prelude::{JsValue, wasm_bindgen};

#[wasm_bindgen]
/// Statistical summaries computed from an image, optionally using a mask.
pub struct ImageStat {
    inner: pillow_rs::StatResult,
}
#[wasm_bindgen]
impl ImageStat {
    /// Computes image statistics, optionally restricting the sample to `mask`.
    #[wasm_bindgen(constructor)]
    pub fn new(img: &Image, mask: Option<Image>) -> Result<ImageStat, JsValue> {
        let s = img
            .inner
            .stat_formatted_with_mask(match mask.as_ref() {
                Some(mask) => pillow_rs::ImageOpsMask::Image(Box::new(mask.inner.clone())),
                None => pillow_rs::ImageOpsMask::None,
            })
            .map_err(err)?;
        Ok(ImageStat { inner: s })
    }
    // VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
    fn val_to_js(&self, v: &pillow_rs::StatValue) -> Result<JsValue, JsValue> {
        use pillow_rs::{StatNumber, StatValue};
        match v {
            StatValue::Int(i) => Ok(JsValue::from_f64(*i as f64)),
            StatValue::Float(f) => Ok(JsValue::from_f64(*f)),
            StatValue::IntList(l) => {
                let arr = js_sys::Array::new();
                for &x in l {
                    arr.push(&JsValue::from_f64(x as f64));
                }
                Ok(arr.into())
            }
            StatValue::BigIntList(values) => {
                let arr = js_sys::Array::new();
                for value in values {
                    arr.push(&stat_integer_to_js(value)?);
                }
                Ok(arr.into())
            }
            StatValue::FloatList(l) => {
                let arr = js_sys::Array::new();
                for &x in l {
                    arr.push(&JsValue::from_f64(x));
                }
                Ok(arr.into())
            }
            StatValue::NumberList(l) => {
                let arr = js_sys::Array::new();
                for x in l {
                    let value = match x {
                        StatNumber::Int(value) => *value as f64,
                        StatNumber::BigInteger(value) => {
                            arr.push(&stat_integer_to_js(value)?);
                            continue;
                        }
                        StatNumber::Float(value) => *value,
                    };
                    arr.push(&JsValue::from_f64(value));
                }
                Ok(arr.into())
            }
            StatValue::ExtremaSingle((min, max)) => {
                let arr = js_sys::Array::new();
                arr.push(&JsValue::from_f64(*min as f64));
                arr.push(&JsValue::from_f64(*max as f64));
                Ok(arr.into())
            }
            StatValue::ExtremaList(l) => {
                let arr = js_sys::Array::new();
                for &(min, max) in l {
                    let pair = js_sys::Array::new();
                    pair.push(&JsValue::from_f64(min as f64));
                    pair.push(&JsValue::from_f64(max as f64));
                    arr.push(&pair);
                }
                Ok(arr.into())
            }
        }
    }
    /// Returns the statistics as a JavaScript object with Pillow-style field names.
    // VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
    pub fn toObject(&self) -> Result<js_sys::Object, JsValue> {
        let obj = js_sys::Object::new();
        js_sys::Reflect::set(&obj, &"count".into(), &self.val_to_js(&self.inner.count)?)?;
        js_sys::Reflect::set(&obj, &"sum".into(), &self.val_to_js(&self.inner.sum)?)?;
        js_sys::Reflect::set(&obj, &"sum2".into(), &self.val_to_js(&self.inner.sum2)?)?;
        js_sys::Reflect::set(&obj, &"mean".into(), &self.val_to_js(&self.inner.mean)?)?;
        js_sys::Reflect::set(&obj, &"median".into(), &self.val_to_js(&self.inner.median)?)?;
        js_sys::Reflect::set(&obj, &"rms".into(), &self.val_to_js(&self.inner.rms)?)?;
        js_sys::Reflect::set(&obj, &"var".into(), &self.val_to_js(&self.inner.var)?)?;
        js_sys::Reflect::set(&obj, &"stddev".into(), &self.val_to_js(&self.inner.stddev)?)?;
        js_sys::Reflect::set(
            &obj,
            &"extrema".into(),
            &self.val_to_js(&self.inner.extrema)?,
        )?;
        Ok(obj)
    }
}

// VERIFY: source=reviewed@2026-12-02; parity=pending; benchmark=pending
fn stat_integer_to_js(value: &pillow_rs::StatInteger) -> Result<JsValue, JsValue> {
    js_sys::BigInt::new(&JsValue::from_str(&value.to_decimal()))
        .map(JsValue::from)
        .map_err(JsValue::from)
}

// ── ImageSequence ────────────────────────────────────────────────
#[wasm_bindgen(js_name = "statFromList")]
/// Computes count, sum, mean, minimum, and maximum for a numeric list.
pub fn stat_from_list(data: Vec<f64>) -> Result<JsValue, JsValue> {
    let (count, sum, mean, min, max) = pillow_rs::stat_from_list(&data);
    let obj = js_sys::Object::new();
    js_sys::Reflect::set(&obj, &JsValue::from_str("count"), &JsValue::from_f64(count))?;
    js_sys::Reflect::set(&obj, &JsValue::from_str("sum"), &JsValue::from_f64(sum))?;
    js_sys::Reflect::set(&obj, &JsValue::from_str("mean"), &JsValue::from_f64(mean))?;
    js_sys::Reflect::set(&obj, &JsValue::from_str("min"), &JsValue::from_f64(min))?;
    js_sys::Reflect::set(&obj, &JsValue::from_str("max"), &JsValue::from_f64(max))?;
    Ok(obj.into())
}

#[wasm_bindgen(js_name = "statFromHistogram")]
/// Computes image statistics from histogram bin counts.
pub fn stat_from_histogram(data: Vec<f64>) -> ImageStat {
    ImageStat {
        inner: pillow_rs::stat_from_histogram(&data),
    }
}

// ══════════════════════════════════════════════════════════════════════════════
// Draw helpers
// ══════════════════════════════════════════════════════════════════════════════
