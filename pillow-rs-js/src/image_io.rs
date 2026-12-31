//! WASM image save and display bindings.

use super::*;
use pillow_rs::Image as RsImage;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::{JsValue, wasm_bindgen};

fn parse_pillow_mode(mode: &str) -> Result<pillow_rs::Mode, JsValue> {
    pillow_rs::Mode::from_pillow_name(mode).ok_or_else(|| {
        err(pillow_rs::PilError::ValueError(
            "unrecognized image mode".into(),
        ))
    })
}

fn putdata_uint8_values(
    image: &mut RsImage,
    data: &JsValue,
    scale: Option<f64>,
    offset: Option<f64>,
) -> Result<(), JsValue> {
    let bytes = js_sys::Uint8Array::new(data).to_vec();
    let entry_count = js_sys::Reflect::get(data, &JsValue::from_str("length"))?
        .as_f64()
        .and_then(|length| {
            (length.is_finite() && length >= 0.0 && length.fract() == 0.0)
                .then_some(length as usize)
        })
        .ok_or_else(|| {
            err(pillow_rs::PilError::TypeError(
                "sequence length must be an integer".to_owned(),
            ))
        })?;
    let scale = scale.unwrap_or(1.0);
    let offset = offset.unwrap_or(0.0);
    if image
        .putdata_bytes_fast_path(&bytes, entry_count, scale, offset)
        .map_err(err)?
    {
        return Ok(());
    }
    let kind = image.putdata_value_kind().map_err(err)?;
    let values = bytes
        .into_iter()
        .chain(std::iter::repeat(0))
        .take(entry_count)
        .map(|value| match kind {
            pillow_rs::PutDataValueKind::Numeric => {
                pillow_rs::PutDataValue::Number(f64::from(value))
            }
            pillow_rs::PutDataValueKind::Components { .. }
            | pillow_rs::PutDataValueKind::NativeU16Components { .. } => {
                pillow_rs::PutDataValue::Packed(i64::from(value))
            }
            pillow_rs::PutDataValueKind::FloatComponents { .. } => {
                pillow_rs::PutDataValue::Number(f64::from(value))
            }
        })
        .collect::<Vec<_>>();
    image.putdata_values(&values, scale, offset).map_err(err)
}

fn putdata_value_from_js(
    value: &JsValue,
    kind: pillow_rs::PutDataValueKind,
) -> Result<pillow_rs::PutDataValue, JsValue> {
    if let Some(number) = value.as_f64() {
        return match kind {
            pillow_rs::PutDataValueKind::Numeric => Ok(pillow_rs::PutDataValue::Number(number)),
            pillow_rs::PutDataValueKind::Components { .. }
            | pillow_rs::PutDataValueKind::NativeU16Components { .. }
                if number.is_finite() && number.fract() == 0.0 =>
            {
                Ok(pillow_rs::PutDataValue::Packed(number as i64))
            }
            pillow_rs::PutDataValueKind::Components { .. } => {
                Ok(pillow_rs::PutDataValue::Number(number))
            }
            pillow_rs::PutDataValueKind::NativeU16Components { .. } => {
                Ok(pillow_rs::PutDataValue::Number(number))
            }
            pillow_rs::PutDataValueKind::FloatComponents { .. } => {
                Ok(pillow_rs::PutDataValue::Number(number))
            }
        };
    }

    if value.is_object() && !value.is_null() {
        let value_of = js_sys::Reflect::get(value, &JsValue::from_str("valueOf"))?;
        if let Ok(function) = value_of.dyn_into::<js_sys::Function>() {
            let primitive = function.call0(value)?;
            if let Some(number) = primitive.as_f64() {
                return match kind {
                    pillow_rs::PutDataValueKind::Numeric => {
                        Ok(pillow_rs::PutDataValue::Number(number))
                    }
                    pillow_rs::PutDataValueKind::Components { .. }
                    | pillow_rs::PutDataValueKind::NativeU16Components { .. }
                        if number.is_finite() && number.fract() == 0.0 =>
                    {
                        Ok(pillow_rs::PutDataValue::Packed(number as i64))
                    }
                    pillow_rs::PutDataValueKind::Components { .. } => {
                        Ok(pillow_rs::PutDataValue::Number(number))
                    }
                    pillow_rs::PutDataValueKind::NativeU16Components { .. } => {
                        Ok(pillow_rs::PutDataValue::Number(number))
                    }
                    pillow_rs::PutDataValueKind::FloatComponents { .. } => {
                        Ok(pillow_rs::PutDataValue::Number(number))
                    }
                };
            }
        }
    }

    if matches!(kind, pillow_rs::PutDataValueKind::FloatComponents { .. }) && value.is_array() {
        let array = js_sys::Array::from(value);
        let components = array
            .iter()
            .map(|item| {
                item.as_f64().ok_or_else(|| {
                    err(pillow_rs::PilError::TypeError(
                        "color components must be numeric".to_owned(),
                    ))
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        return Ok(pillow_rs::PutDataValue::FloatComponents(components));
    }
    if let Some(values) = js_integer_array(value) {
        if values.len() == 1 {
            return Ok(pillow_rs::PutDataValue::Packed(values[0]));
        }
        return Ok(pillow_rs::PutDataValue::Components(
            values.into_iter().map(i128::from).collect(),
        ));
    }
    if value.is_array() && js_sys::Array::from(value).length() == 1 {
        if matches!(
            kind,
            pillow_rs::PutDataValueKind::Components { channels: 2 }
                | pillow_rs::PutDataValueKind::NativeU16Components { channels: 2 }
        ) {
            return Err(err(pillow_rs::PilError::SystemError(
                "new style getargs format but argument is not a tuple".to_owned(),
            )));
        }
        return Err(err(pillow_rs::PilError::TypeError(
            "color must be int, or tuple of one, three or four elements".to_owned(),
        )));
    }
    Err(err(pillow_rs::PilError::TypeError(
        "color must be int or tuple".to_owned(),
    )))
}

fn putdata_length(data: &JsValue) -> Result<usize, JsValue> {
    let value = js_sys::Reflect::get(data, &JsValue::from_str("length"))?;
    let Some(length) = value.as_f64() else {
        return Err(err(pillow_rs::PilError::TypeError(
            "argument must be a sequence".to_owned(),
        )));
    };
    if !length.is_finite() || length < 0.0 || length.fract() != 0.0 {
        return Err(err(pillow_rs::PilError::TypeError(
            "sequence length must be an integer".to_owned(),
        )));
    }
    usize::try_from(length as u128).map_err(|_| {
        err(pillow_rs::PilError::TypeError(
            "sequence length must be an integer".to_owned(),
        ))
    })
}

fn plain_numeric_array_value(value: &JsValue, kind: pillow_rs::PutDataValueKind) -> bool {
    if value.as_f64().is_some() {
        return true;
    }
    if matches!(kind, pillow_rs::PutDataValueKind::Numeric) {
        return false;
    }
    if !value.is_array() {
        return false;
    }
    let Ok(length) = putdata_length(value) else {
        return false;
    };
    if !kind.accepts_component_arity(length) {
        return false;
    }
    let object: &js_sys::Object = value.unchecked_ref();
    (0..length).all(|index| {
        let descriptor =
            js_sys::Object::get_own_property_descriptor(object, &JsValue::from_f64(index as f64));
        if descriptor.is_null() || descriptor.is_undefined() {
            return false;
        }
        let Ok(component) = js_sys::Reflect::get(&descriptor, &JsValue::from_str("value")) else {
            return false;
        };
        component.as_f64().is_some_and(|number| match kind {
            pillow_rs::PutDataValueKind::FloatComponents { .. } => true,
            pillow_rs::PutDataValueKind::Components { .. }
            | pillow_rs::PutDataValueKind::NativeU16Components { .. } => {
                number.is_finite() && number.fract() == 0.0
            }
            pillow_rs::PutDataValueKind::Numeric => false,
        })
    })
}

fn simple_putdata_array(data: &JsValue, kind: pillow_rs::PutDataValueKind) -> bool {
    let Ok(length) = putdata_length(data) else {
        return false;
    };
    let object: &js_sys::Object = data.unchecked_ref();
    (0..length).all(|index| {
        let descriptor =
            js_sys::Object::get_own_property_descriptor(object, &JsValue::from_f64(index as f64));
        if descriptor.is_null() || descriptor.is_undefined() {
            return false;
        }
        let Ok(value) = js_sys::Reflect::get(&descriptor, &JsValue::from_str("value")) else {
            return false;
        };
        plain_numeric_array_value(&value, kind)
    })
}

fn collect_putdata_sequence(data: &JsValue, length: usize) -> Result<Vec<JsValue>, JsValue> {
    let mut values = Vec::with_capacity(length);
    match js_sys::try_iter(data) {
        Ok(Some(iterator)) => {
            for value in iterator {
                values.push(value.map_err(|_| {
                    err(pillow_rs::PilError::TypeError(
                        "argument must be a sequence".to_owned(),
                    ))
                })?);
            }
        }
        Ok(None) => {
            for index in 0..length {
                values.push(
                    js_sys::Reflect::get(data, &JsValue::from_f64(index as f64)).map_err(|_| {
                        err(pillow_rs::PilError::TypeError(
                            "argument must be a sequence".to_owned(),
                        ))
                    })?,
                );
            }
        }
        Err(_) => {
            return Err(err(pillow_rs::PilError::TypeError(
                "argument must be a sequence".to_owned(),
            )));
        }
    }
    Ok(values)
}

fn putdata_array_values(
    image: &mut RsImage,
    data: &JsValue,
    scale: Option<f64>,
    offset: Option<f64>,
) -> Result<(), JsValue> {
    if !data.is_array() && (!data.is_object() || data.is_null()) {
        return Err(err(pillow_rs::PilError::TypeError(
            "argument must be a sequence".to_owned(),
        )));
    }
    let length = putdata_length(data)?;
    image.validate_putdata_length(length).map_err(err)?;
    let kind = image.putdata_value_kind().map_err(err)?;

    if data.is_array() && simple_putdata_array(data, kind) {
        let mut values = Vec::with_capacity(length);
        for index in 0..length {
            let value = js_sys::Reflect::get(data, &JsValue::from_f64(index as f64))?;
            values.push(putdata_value_from_js(&value, kind)?);
        }
        return image
            .putdata_values(&values, scale.unwrap_or(1.0), offset.unwrap_or(0.0))
            .map_err(err);
    }

    let scale = scale.unwrap_or(1.0);
    let offset = offset.unwrap_or(0.0);
    if data.is_array() {
        let mut context = image.putdata_execution_context();
        for index in 0..length {
            let value =
                js_sys::Reflect::get(data, &JsValue::from_f64(index as f64)).map_err(|_| {
                    err(pillow_rs::PilError::TypeError(
                        "argument must be a sequence".to_owned(),
                    ))
                })?;
            let value = putdata_value_from_js(&value, kind)?;
            image
                .putdata_value_at_with_context(index, &value, scale, offset, &mut context)
                .map_err(err)?;
        }
        return Ok(());
    }

    let raw_values = collect_putdata_sequence(data, length)?;
    image
        .validate_putdata_length(raw_values.len())
        .map_err(err)?;
    let values = raw_values
        .iter()
        .map(|value| putdata_value_from_js(value, kind))
        .collect::<Result<Vec<_>, _>>()?;
    image.putdata_values(&values, scale, offset).map_err(err)
}

#[wasm_bindgen]
impl Image {
    /// Encodes the image as PNG and returns the encoded bytes.
    #[wasm_bindgen(js_name = "save")]
    pub fn save(&mut self) -> Result<Vec<u8>, JsValue> {
        // Returns PNG-encoded bytes for download (browser) or fs.writeFile (server).
        // Uses the image crate's PNG encoder built into pillow-rs.
        self.inner.to_png_bytes().map_err(err)
    }

    /// Encodes the image using a format name or filename extension.
    ///
    /// Missing format and extension values are resolved by the core save-format rules.
    #[wasm_bindgen(js_name = "saveWithInput")]
    pub fn save_with_input(
        &mut self,
        format: JsValue,
        extension: JsValue,
    ) -> Result<Vec<u8>, JsValue> {
        let format = js_optional_string(&format, "format")?;
        let extension = js_optional_string(&extension, "extension")?;
        let resolved =
            RsImage::resolve_save_format(format.as_deref(), extension.as_deref()).map_err(err)?;
        self.inner.encode(&resolved).map_err(err)
    }

    /// Encode the image in the selected format with Pillow-style save options.
    #[wasm_bindgen(js_name = "saveWithOptions")]
    pub fn save_with_options(
        &self,
        format: &str,
        option_pairs: Vec<String>,
    ) -> Result<Vec<u8>, JsValue> {
        if !option_pairs.len().is_multiple_of(2) {
            return Err(err(pillow_rs::PilError::ValueError(
                "encoder options must be key/value pairs".to_owned(),
            )));
        }
        let options: Vec<(String, String)> = option_pairs
            .chunks_exact(2)
            .map(|pair| {
                let key = if format.eq_ignore_ascii_case("PNG") && pair[0] == "compress_level" {
                    "compression".to_owned()
                } else {
                    pair[0].clone()
                };
                (key, pair[1].clone())
            })
            .collect();
        self.inner
            .encode_with_options(format, &options)
            .map_err(err)
    }

    #[wasm_bindgen(js_name = "show")]
    /// Does nothing in the WASM binding because it has no desktop display service.
    pub fn show(&self) {}

    #[wasm_bindgen(js_name = "close")]
    /// Does nothing in the WASM binding; there is no external image resource to close.
    pub fn close(&self) {}

    #[wasm_bindgen(js_name = "draftFn")]
    /// Returns `null`; WASM images have no decoder state for draft optimization.
    pub fn draft_fn(&self, _m: &str, _w: u32, _h: u32) -> JsValue {
        JsValue::null()
    }

    #[wasm_bindgen(js_name = "toqimage")]
    /// Returns a JavaScript message indicating that Qt images are unavailable in WASM.
    pub fn toqimage(&self) -> JsValue {
        JsValue::from_str("Qt not available in WASM")
    }

    #[wasm_bindgen(js_name = "toqpixmap")]
    /// Returns a JavaScript message indicating that Qt pixmaps are unavailable in WASM.
    pub fn toqpixmap(&self) -> JsValue {
        JsValue::from_str("Qt not available in WASM")
    }

    #[wasm_bindgen(js_name = "getim")]
    /// Returns `null`; the native Pillow imaging-core handle is not exposed in WASM.
    pub fn getim(&self) -> JsValue {
        JsValue::null()
    }
}

#[wasm_bindgen]
impl Image {
    /// Selects a frame in a multi-frame image.
    #[wasm_bindgen(js_name = "seek")]
    pub fn seek(&mut self, f: u32) -> Result<(), JsValue> {
        self.inner.seek(f).map_err(err)
    }
    /// Returns the current frame index.
    #[wasm_bindgen(js_name = "tell")]
    pub fn tell_js(&self) -> u32 {
        self.inner.tell()
    }
    /// Materializes the current image frame.
    #[wasm_bindgen(js_name = "load")]
    pub fn load(&mut self) -> Result<(), JsValue> {
        self.inner.load().map_err(err)
    }
    /// Verifies the current image's decoded data and returns any validation error.
    #[wasm_bindgen(js_name = "verify")]
    pub fn verify(&self) -> Result<(), JsValue> {
        self.inner.verify().map_err(err)
    }
    /// Creates an image from raw pixel bytes in the requested mode and dimensions.
    #[wasm_bindgen(js_name = "fromBytes")]
    pub fn frombytes(&self, m: &str, w: u32, h: u32, d: Vec<u8>) -> Result<Image, JsValue> {
        RsImage::frombytes(parse_pillow_mode(m)?, (w, h), &d)
            .map(|i| Image { inner: i })
            .map_err(err)
    }
    /// Replaces this image's contents with raw bytes in the requested mode and dimensions.
    #[wasm_bindgen(js_name = "fromBytesInPlace")]
    pub fn frombytes_in_place(
        &mut self,
        m: &str,
        w: u32,
        h: u32,
        d: Vec<u8>,
    ) -> Result<(), JsValue> {
        self.inner = RsImage::frombytes(parse_pillow_mode(m)?, (w, h), &d).map_err(err)?;
        Ok(())
    }
    /// Pastes an image or color value into this image, with an optional box and mask.
    #[wasm_bindgen(js_name = "pasteValue")]
    pub fn paste_value(
        &mut self,
        source: JsValue,
        box_value: Option<JsValue>,
        mask: Option<JsValue>,
    ) -> Result<(), JsValue> {
        self.inner
            .paste_with_input(
                js_paste_source(&source),
                js_paste_box(box_value.as_ref()),
                js_paste_mask(mask.as_ref()),
            )
            .map_err(err)
    }
    /// Pastes an image or color value into this image using `mask`.
    #[wasm_bindgen(js_name = "pasteValueMasked")]
    pub fn paste_value_masked(
        &mut self,
        source: JsValue,
        box_value: Option<JsValue>,
        mask: &Image,
    ) -> Result<(), JsValue> {
        self.inner
            .paste_with_input(
                js_paste_source(&source),
                js_paste_box(box_value.as_ref()),
                pillow_rs::PasteMaskInput::Image(Box::new(mask.inner.clone())),
            )
            .map_err(err)
    }
    /// Writes sequence values into the image, applying optional scale and offset values.
    ///
    /// `data` must be a byte array or an array of numeric or pixel-component values.
    #[wasm_bindgen(js_name = "putdataValues")]
    pub fn putdata_values(
        &mut self,
        data: JsValue,
        scale: Option<f64>,
        offset: Option<f64>,
    ) -> Result<(), JsValue> {
        if data.is_instance_of::<js_sys::Uint8Array>() {
            return putdata_uint8_values(&mut self.inner, &data, scale, offset);
        }
        putdata_array_values(&mut self.inner, &data, scale, offset)
    }

    /// Reports whether a plain array can use the callback-free bulk path.
    #[wasm_bindgen(js_name = "__putdataArrayIsSimple")]
    pub fn putdata_array_is_simple(&self, data: JsValue) -> Result<bool, JsValue> {
        if !data.is_array() {
            return Ok(false);
        }
        let kind = self.inner.putdata_value_kind().map_err(err)?;
        Ok(simple_putdata_array(&data, kind))
    }

    /// Validates the public sequence length before value access or coercion.
    #[wasm_bindgen(js_name = "__validatePutdataLength")]
    pub fn validate_putdata_length(&self, length: usize) -> Result<(), JsValue> {
        self.inner.validate_putdata_length(length).map_err(err)
    }

    /// Applies one already-coerced public value before the next list item is read.
    #[wasm_bindgen(js_name = "__putdataValueAt")]
    pub fn putdata_value_at(
        &mut self,
        index: usize,
        value: JsValue,
        scale: Option<f64>,
        offset: Option<f64>,
    ) -> Result<(), JsValue> {
        let kind = self.inner.putdata_value_kind().map_err(err)?;
        let value = putdata_value_from_js(&value, kind)?;
        self.inner
            .putdata_value_at(index, &value, scale.unwrap_or(1.0), offset.unwrap_or(0.0))
            .map_err(err)
    }

    /// Writes raw bytes to the image using the core `putdata` semantics.
    #[wasm_bindgen(js_name = "putdata")]
    pub fn putdata(&mut self, d: Vec<u8>) -> Result<(), JsValue> {
        self.inner.putdata(&d).map_err(err)
    }
    /// Applies an affine transform to an output image of the requested dimensions.
    ///
    /// `size` must contain exactly two dimensions.
    #[wasm_bindgen(js_name = "transform")]
    pub fn transform(&self, sz: Vec<u32>, d: Vec<f64>) -> Result<Image, JsValue> {
        let [width, height] = sz.as_slice() else {
            return Err(err(pillow_rs::PilError::TypeError(
                "size must be a two-item sequence".to_owned(),
            )));
        };
        self.inner
            .transform_public(
                (*width, *height),
                0,
                Some(pillow_rs::TransformData::Affine(d)),
                0,
                1,
                None,
            )
            .map(|i| Image { inner: i })
            .map_err(err)
    }
    /// Applies a transform with explicit method, data, resampling, fill, and fill color.
    #[wasm_bindgen(js_name = "transformWithInput")]
    pub fn transform_with_input(
        &self,
        size: JsValue,
        method: i32,
        data: JsValue,
        resample: i32,
        fill: i32,
        fillcolor: JsValue,
    ) -> Result<Image, JsValue> {
        let size = js_integer_array(&size).ok_or_else(|| {
            err(pillow_rs::PilError::TypeError(
                "size must be a two-item sequence".to_owned(),
            ))
        })?;
        if size.len() != 2 {
            return Err(err(pillow_rs::PilError::TypeError(format!(
                "size must be a two-item sequence, not {}",
                size.len()
            ))));
        }
        let size = (
            u32::try_from(size[0]).map_err(|_| {
                err(pillow_rs::PilError::ValueError(
                    "width and height must be >= 0".to_owned(),
                ))
            })?,
            u32::try_from(size[1]).map_err(|_| {
                err(pillow_rs::PilError::ValueError(
                    "width and height must be >= 0".to_owned(),
                ))
            })?,
        );
        let mode = self.inner.mode_identity().map_err(err)?;
        let fillcolor = js_transform_fill(&fillcolor, mode)?;
        self.inner
            .transform_public(
                size,
                method,
                js_transform_data(&data)?,
                resample,
                fill,
                fillcolor,
            )
            .map(|i| Image { inner: i })
            .map_err(err)
    }
    /// Returns the raw pixel bytes for the current image mode.
    #[wasm_bindgen(js_name = "toBytes")]
    pub fn tobytes(&self) -> Result<Vec<u8>, JsValue> {
        self.inner.tobytes().map_err(err)
    }
    /// Encodes raw pixel bytes using the named encoder and its arguments.
    #[wasm_bindgen(js_name = "toBytesEncoded")]
    pub fn tobytes_encoded(
        &self,
        encoder_name: &str,
        args: Vec<String>,
    ) -> Result<Vec<u8>, JsValue> {
        let mode = self.inner.mode_identity().map_err(err)?;
        self.inner
            .tobytes_encoded(mode, encoder_name, &args)
            .map_err(err)
    }
    /// Returns a copy of this image.
    #[wasm_bindgen(js_name = "copy")]
    pub fn copy(&self) -> Image {
        Image {
            inner: self.inner.copy(),
        }
    }
    #[wasm_bindgen(js_name = "tobitmap")]
    /// Encodes the image as a one-bit bitmap.
    // VERIFY: source=reviewed@2026-12-10; parity=pending; benchmark=pending
    pub fn tobitmap(&mut self) -> Result<Vec<u8>, JsValue> {
        self.inner.tobitmap().map_err(err)
    }
    // More methods
    #[wasm_bindgen(js_name = "getpalette")]
    /// Returns palette bytes in the palette's natural layout by default, or in the requested `rawmode`.
    pub fn getpalette(&self, rawmode: Option<String>) -> Result<Option<Vec<u8>>, JsValue> {
        self.inner
            .getpalette_with_input(rawmode.as_deref())
            .map_err(err)
    }
    #[wasm_bindgen(js_name = "putpalette")]
    /// Sets the image palette from bytes, interpreting them in `rawmode` or RGB by default.
    pub fn putpalette(&mut self, data: Vec<u8>, rawmode: Option<String>) -> Result<(), JsValue> {
        self.inner
            .putpalette(&data, rawmode.as_deref().unwrap_or("RGB"))
            .map_err(err)
    }
    #[wasm_bindgen(js_name = "getexif")]
    /// Returns the image's EXIF metadata bytes.
    pub fn getexif(&self) -> Vec<u8> {
        self.inner.getexif()
    }
    #[wasm_bindgen(js_name = "getxmp")]
    /// Returns an empty XMP object representation; XMP extraction is not implemented here.
    pub fn getxmp(&self) -> JsValue {
        JsValue::from_str("{}")
    }
    #[wasm_bindgen(js_name = "getChildImages")]
    /// Returns no child images in the current WASM image sequence implementation.
    pub fn get_child_images(&self) -> Vec<Image> {
        vec![]
    }
    #[wasm_bindgen(js_name = "getFlattenedData")]
    /// Returns the image's raw pixel bytes without encoding a file format.
    pub fn get_flattened(&self) -> Result<Vec<u8>, JsValue> {
        self.inner.tobytes().map_err(err)
    }
    #[wasm_bindgen(js_name = "applyTransparency")]
    /// Applies pending palette transparency data to the image.
    pub fn apply_transparency(&mut self) -> Result<(), JsValue> {
        self.inner.apply_transparency().map_err(err)
    }
    #[wasm_bindgen(js_name = "paletteMode")]
    /// Returns the palette mode when the image has a palette.
    pub fn palette_mode(&self) -> Option<String> {
        self.inner.palette_mode().map(str::to_owned)
    }
    #[wasm_bindgen(js_name = "paletteRgba")]
    /// Returns the palette expanded to RGBA entries when available.
    pub fn palette_rgba(&self) -> Result<Option<Vec<u8>>, JsValue> {
        self.inner.getpalette_rgba().map_err(err)
    }
    #[wasm_bindgen(js_name = "pendingTransparencyIndex")]
    /// Returns a pending palette transparency index, if one is present.
    pub fn pending_transparency_index(&self) -> Option<u8> {
        match self.inner.pending_palette_transparency() {
            Some(pillow_rs::PaletteTransparency::Index(index)) => Some(index),
            _ => None,
        }
    }
    #[wasm_bindgen(js_name = "pendingTransparencyTable")]
    /// Returns a pending per-entry palette transparency table, if one is present.
    pub fn pending_transparency_table(&self) -> Option<Vec<u8>> {
        match self.inner.pending_palette_transparency() {
            Some(pillow_rs::PaletteTransparency::Table(alpha)) => Some(alpha),
            _ => None,
        }
    }
    #[wasm_bindgen(js_name = "hasTransparencyData")]
    /// Reports whether the image still has unapplied transparency data.
    pub fn has_transparency_data(&self) -> bool {
        self.inner.has_transparency_data()
    }
    #[wasm_bindgen(js_name = "draft")]
    /// Returns `null`; WASM images have no decoder state for draft optimization.
    pub fn draft(&self) -> JsValue {
        JsValue::null()
    }
    #[wasm_bindgen(js_name = "putpixelRaw")]
    /// Writes the supplied RGBA components at `(x, y)` using the image's pixel mode.
    pub fn putpixel_raw(
        &mut self,
        x: u32,
        y: u32,
        r: u8,
        g: u8,
        b: u8,
        a: u8,
    ) -> Result<(), JsValue> {
        self.inner.putpixel(x, y, r, g, b, a).map_err(err)
    }

    /// Formats the image dimensions and mode as a diagnostic string.
    pub fn repr(&mut self) -> Result<String, JsValue> {
        let (w, h) = self.inner.size().map_err(err)?;
        let m = self.inner.mode().map_err(err)?;
        Ok(format!("<Image {}x{} {}>", w, h, m))
    }
}

#[wasm_bindgen]
/// Single-pass iterator over the frame exposed by the current WASM image sequence.
pub struct ImageSequence {
    image: Image,
    yielded: bool,
}
#[wasm_bindgen]
impl ImageSequence {
    /// Creates a sequence that yields a clone of `img` once.
    #[wasm_bindgen(constructor)]
    pub fn new(img: &Image) -> ImageSequence {
        ImageSequence {
            image: Image {
                inner: img.inner.clone(),
            },
            yielded: false,
        }
    }
    #[wasm_bindgen(js_name = "next")]
    /// Returns the sequence image once, then returns `undefined` on later calls.
    pub fn next_frame(&mut self) -> Option<Image> {
        if self.yielded {
            return None;
        }
        self.yielded = true;
        Some(Image {
            inner: self.image.inner.clone(),
        })
    }
}

#[wasm_bindgen(js_name = "imageOpen")]
/// Rejects path-based opening; WASM callers must pass encoded bytes to `Image.open`.
pub fn image_open_path(_path: &str) -> Result<Image, JsValue> {
    Err(JsValue::from_str(
        "Use Image.open(bytes) instead of file path in WASM",
    ))
}
#[wasm_bindgen(js_name = "imageNew")]
/// Creates a new image filled with the supplied RGBA color.
pub fn image_new(mode: &str, w: u32, h: u32, r: u8, g: u8, b: u8, a: u8) -> Result<Image, JsValue> {
    RsImage::new(w, h, parse_pillow_mode(mode)?, (r, g, b, a))
        .map(|i| Image { inner: i })
        .map_err(err)
}

#[wasm_bindgen(js_name = "imageNewWithInput")]
/// Creates an image from a mode-aware JavaScript color value.
pub fn image_new_with_input(mode: &str, w: u32, h: u32, color: JsValue) -> Result<Image, JsValue> {
    let mode = parse_pillow_mode(mode)?;
    let input = js_new_color_input(
        mode,
        (!color.is_null() && !color.is_undefined()).then_some(&color),
    )?;
    RsImage::new_with_input(w, h, mode, input)
        .map(|i| Image { inner: i })
        .map_err(err)
}

#[wasm_bindgen(js_name = "fromBytesFn")]
/// Decodes raw pixel bytes using the named raw decoder, or `raw` by default.
pub fn from_bytes_fn(
    mode: &str,
    w: u32,
    h: u32,
    data: Vec<u8>,
    decoder_name: Option<String>,
) -> Result<Image, JsValue> {
    let decoder_name = decoder_name.unwrap_or_else(|| "raw".to_owned());
    if decoder_name != "raw" {
        return Err(err(pillow_rs::PilError::IOError(format!(
            "decoder {decoder_name} not available"
        ))));
    }
    pillow_rs::image_frombytes(parse_pillow_mode(mode)?, (w, h), &data, &decoder_name)
        .map(|i| Image { inner: i })
        .map_err(err)
}

#[wasm_bindgen(js_name = "fromArrayFn")]
/// Creates an image from array shape, dtype, optional mode, and pixel bytes.
pub fn from_array_fn(
    shape: Vec<f64>,
    typestr: &str,
    mode: Option<String>,
    data: Vec<u8>,
) -> Result<Image, JsValue> {
    let shape = shape
        .into_iter()
        .map(|value| {
            if !value.is_finite() || value < 0.0 || value.fract() != 0.0 {
                return Err(err(pillow_rs::PilError::OverflowError(
                    "signed integer is greater than maximum".into(),
                )));
            }
            usize::try_from(value as u128).map_err(|_| {
                err(pillow_rs::PilError::OverflowError(
                    "signed integer is greater than maximum".into(),
                ))
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mode = mode.map(|name| parse_pillow_mode(&name)).transpose()?;
    let layout = pillow_rs::resolve_array_layout(&shape, typestr, mode).map_err(err)?;
    pillow_rs::from_resolved_array_interface(&layout, &data)
        .map(|i| Image { inner: i })
        .map_err(err)
}

#[wasm_bindgen(js_name = "openFn")]
/// Opens encoded bytes, optionally restricting the decoder to selected formats.
pub fn open_fn(data: Vec<u8>, mode: JsValue, formats: JsValue) -> Result<Image, JsValue> {
    let mode = if mode.is_null() || mode.is_undefined() {
        pillow_rs::OpenModeInput::None
    } else if let Some(name) = mode.as_string() {
        pillow_rs::OpenModeInput::Name(name)
    } else {
        pillow_rs::OpenModeInput::Invalid(js_value_display(&mode))
    };
    let formats = if formats.is_null() || formats.is_undefined() {
        pillow_rs::OpenFormatsInput::None
    } else if formats.is_array() {
        let values = js_sys::Array::from(&formats)
            .iter()
            .map(|value| value.as_string())
            .collect::<Option<Vec<_>>>();
        match values {
            Some(values) => pillow_rs::OpenFormatsInput::Names(values),
            None => pillow_rs::OpenFormatsInput::Invalid(js_value_type_name(&formats)),
        }
    } else {
        pillow_rs::OpenFormatsInput::Invalid(js_value_type_name(&formats))
    };
    let format_names = pillow_rs::validate_open_inputs(mode, formats).map_err(err)?;
    let format_refs = format_names
        .as_ref()
        .map(|values| values.iter().map(String::as_str).collect::<Vec<_>>());
    RsImage::open_bytes_with_formats(data, format_refs.as_deref())
        .map(|i| Image { inner: i })
        .map_err(err)
}

#[wasm_bindgen(js_name = "validateOpenInputs")]
/// Validates the optional mode and format-list arguments used by `openFn`.
pub fn validate_open_inputs(mode: JsValue, formats: JsValue) -> Result<(), JsValue> {
    let mode = if mode.is_null() || mode.is_undefined() {
        pillow_rs::OpenModeInput::None
    } else if let Some(name) = mode.as_string() {
        pillow_rs::OpenModeInput::Name(name)
    } else {
        pillow_rs::OpenModeInput::Invalid(js_value_display(&mode))
    };
    let formats = if formats.is_null() || formats.is_undefined() {
        pillow_rs::OpenFormatsInput::None
    } else if formats.is_array() {
        let values = js_sys::Array::from(&formats)
            .iter()
            .map(|value| value.as_string())
            .collect::<Option<Vec<_>>>();
        match values {
            Some(values) => pillow_rs::OpenFormatsInput::Names(values),
            None => pillow_rs::OpenFormatsInput::Invalid(js_value_type_name(&formats)),
        }
    } else {
        pillow_rs::OpenFormatsInput::Invalid(js_value_type_name(&formats))
    };
    pillow_rs::validate_open_inputs(mode, formats)
        .map(|_| ())
        .map_err(err)
}

#[wasm_bindgen(js_name = "validateOpenSource")]
/// Validates that the supplied bytes can be used as an image source.
pub fn validate_open_source(data: Vec<u8>) -> Result<(), JsValue> {
    pillow_rs::validate_open_source_bytes(&data)
        .map(|_| ())
        .map_err(err)
}

#[wasm_bindgen(js_name = "imageNewPaletteIndex")]
/// Creates a palette-index image initialized to `index`.
pub fn image_new_palette_index(w: u32, h: u32, index: u8) -> Image {
    Image {
        inner: RsImage::new_palette_index(w, h, index),
    }
}

// ── ImageChops ───────────────────────────────────────────────────

#[wasm_bindgen(js_name = "exifOrientation")]
/// Returns the EXIF orientation value found in the supplied metadata bytes.
pub fn exif_orientation(raw: Vec<u8>) -> Option<u32> {
    pillow_rs::exif_get_orientation(&raw)
}

#[wasm_bindgen(js_name = "exifRemoveOrientation")]
/// Returns EXIF metadata bytes with the orientation entry removed.
pub fn exif_remove_orientation(raw: Vec<u8>) -> Vec<u8> {
    pillow_rs::exif_remove_orientation(&raw)
}

// ══════════════════════════════════════════════════════════════════════════════
// ImageModule — module-level operations
// ══════════════════════════════════════════════════════════════════════════════
