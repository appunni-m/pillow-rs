//! Generic `ImageBuffer` and associated iterator types.
//!
//! This module provides the `ImageBuffer<P, Container>` generic struct and type
//! aliases like `RgbImage`, `GrayImage`, etc., matching the `image` crate.

use std::hash::{Hash, Hasher};
use std::marker::PhantomData;
use std::ops::{Deref, DerefMut, Index, IndexMut, Range};

use crate::error::PilError;

use super::color::{FromColor, Luma, LumaA, Rgb, Rgba};

use super::traits::{GenericImage, GenericImageView, Pixel, Primitive};

#[path = "buffer/mutable.rs"]
mod mutable;

mod hidden_lanes;
pub(crate) use self::hidden_lanes::HiddenPixelLanes;

mod iterators;
pub use self::iterators::{
    EnumeratePixels, EnumeratePixelsMut, EnumerateRows, EnumerateRowsMut, Pixels, PixelsMut, Rows,
    RowsMut,
};

// ---------------------------------------------------------------------------
// ImageBuffer
// ---------------------------------------------------------------------------

/// Generic image buffer parameterised by its Pixel type and Container.
#[derive(Debug)]
pub struct ImageBuffer<P: Pixel, Container> {
    width: u32,
    height: u32,
    _phantom: PhantomData<P>,
    data: Container,
    hidden_pixel_lanes: Option<HiddenPixelLanes>,
}

// Hidden physical lanes affect Pillow-compatible byte operations, but they
// are not part of the typed buffer's logical-pixel equality or hash contract.
impl<P: Pixel, Container: PartialEq> PartialEq for ImageBuffer<P, Container> {
    fn eq(&self, other: &Self) -> bool {
        self.width == other.width && self.height == other.height && self.data == other.data
    }
}

impl<P: Pixel, Container: Eq> Eq for ImageBuffer<P, Container> {}

impl<P: Pixel, Container: Hash> Hash for ImageBuffer<P, Container> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.width.hash(state);
        self.height.hash(state);
        self.data.hash(state);
    }
}

// Generic implementation, shared along all image buffers
impl<P, Container> ImageBuffer<P, Container>
where
    P: Pixel,
    Container: Deref<Target = [P::Subpixel]>,
{
    // VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
    /// Constructs a buffer from a generic container.
    ///
    /// Returns `None` if the container is not big enough.
    pub fn from_raw(width: u32, height: u32, buf: Container) -> Option<ImageBuffer<P, Container>> {
        if Self::check_image_fits(width, height, buf.len()) {
            Some(ImageBuffer {
                data: buf,
                width,
                height,
                _phantom: PhantomData,
                hidden_pixel_lanes: None,
            })
        } else {
            None
        }
    }

    /// Converts pixels into a new typed buffer while reporting allocation errors.
    // VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
    pub(crate) fn try_convert<ToType>(
        &self,
    ) -> Result<ImageBuffer<ToType, Vec<ToType::Subpixel>>, PilError>
    where
        ToType: Pixel + FromColor<P>,
    {
        let mut output = ImageBuffer::try_new(self.width, self.height)?;
        convert_pixels(self, &mut output);
        Ok(output)
    }

    /// Returns the underlying raw buffer
    pub fn into_raw(self) -> Container {
        self.data
    }

    /// Returns the underlying raw buffer
    pub fn as_raw(&self) -> &Container {
        &self.data
    }

    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
    /// Returns physical lanes omitted by this buffer's logical pixel carrier.
    pub(crate) fn hidden_pixel_lanes(&self) -> Option<&HiddenPixelLanes> {
        self.hidden_pixel_lanes.as_ref()
    }

    // VERIFY: source=reviewed@2026-12-07; allocation=none; parity=pending; benchmark=pending
    /// Returns mutable physical lanes for a uniquely borrowed raster buffer.
    pub(crate) fn hidden_pixel_lanes_mut(&mut self) -> Option<&mut HiddenPixelLanes> {
        self.hidden_pixel_lanes.as_mut()
    }

    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
    pub(crate) fn take_hidden_pixel_lanes(&mut self) -> Option<HiddenPixelLanes> {
        self.hidden_pixel_lanes.take()
    }

    // VERIFY: source=reviewed@2026-12-11; parity=pending; benchmark=pending
    /// Replaces hidden physical lanes after validating the image extent.
    pub(crate) fn replace_hidden_pixel_lanes(&mut self, lanes: Option<HiddenPixelLanes>) -> bool {
        let Some(pixel_count) = (self.width as usize).checked_mul(self.height as usize) else {
            return false;
        };
        if pixel_count == 0 {
            self.hidden_pixel_lanes = None;
            return lanes.map_or(true, |value| value.pixel_count() == 0);
        }
        if lanes
            .as_ref()
            .is_some_and(|value| value.pixel_count() != pixel_count)
        {
            return false;
        }
        self.hidden_pixel_lanes = lanes;
        true
    }

    // VERIFY: source=reviewed@2026-12-06; allocation=fallible; parity=pending; benchmark=pending
    /// Carries physical lanes from a source buffer through a pixel-index map.
    pub(crate) fn remap_hidden_pixel_lanes_from<F>(
        &mut self,
        source: &Self,
        source_index: F,
    ) -> Result<bool, crate::error::PilError>
    where
        F: FnMut(usize) -> usize,
    {
        let Some(lanes) = source.hidden_pixel_lanes() else {
            self.hidden_pixel_lanes = None;
            return Ok(true);
        };
        let Some(pixel_count) = (self.width as usize).checked_mul(self.height as usize) else {
            return Ok(false);
        };
        if pixel_count == 0 {
            self.hidden_pixel_lanes = None;
            return Ok(true);
        }
        let Some(lanes) = lanes.remap(pixel_count, source_index)? else {
            return Ok(false);
        };
        self.hidden_pixel_lanes = Some(lanes);
        Ok(true)
    }

    /// The width and height of this image.
    pub fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// The width of this image.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// The height of this image.
    pub fn height(&self) -> u32 {
        self.height
    }

    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
    fn inner_pixels(&self) -> &[P::Subpixel] {
        let len = Self::image_buffer_len(self.width, self.height).unwrap_or(0);
        &self.data[..len]
    }

    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
    /// Returns an iterator over the pixels of this image.
    pub fn pixels(&self) -> Pixels<'_, P> {
        Pixels {
            chunks: self
                .inner_pixels()
                .chunks_exact(<P as Pixel>::CHANNEL_COUNT as usize),
        }
    }

    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
    /// Returns an iterator over the rows of this image.
    pub fn rows(&self) -> Rows<'_, P> {
        Rows::with_image(&self.data, self.width, self.height)
    }

    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
    /// Enumerates over the pixels of the image.
    pub fn enumerate_pixels(&self) -> EnumeratePixels<'_, P> {
        EnumeratePixels {
            pixels: self.pixels(),
            x: 0,
            y: 0,
            width: self.width,
        }
    }

    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
    /// Enumerates over the rows of the image.
    pub fn enumerate_rows(&self) -> EnumerateRows<'_, P> {
        EnumerateRows {
            rows: self.rows(),
            y: 0,
            width: self.width,
        }
    }

    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
    /// Gets a reference to the pixel at location `(x, y)`.
    ///
    /// # Panics
    ///
    /// Panics if `(x, y)` is out of the bounds `(width, height)`.
    #[inline]
    #[track_caller]
    pub fn get_pixel(&self, x: u32, y: u32) -> &P {
        match self.pixel_indices(x, y) {
            None => {
                panic!(
                    "Image index {:?} out of bounds {:?}",
                    (x, y),
                    (self.width, self.height)
                )
            }
            Some(pixel_indices) => <P as Pixel>::from_slice(&self.data[pixel_indices]),
        }
    }

    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
    /// Gets a reference to the pixel at location `(x, y)` or returns `None` if
    /// the index is out of the bounds `(width, height)`.
    pub fn get_pixel_checked(&self, x: u32, y: u32) -> Option<&P> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let num_channels = <P as Pixel>::CHANNEL_COUNT as usize;
        let i = (y as usize)
            .saturating_mul(self.width as usize)
            .saturating_add(x as usize)
            .saturating_mul(num_channels);

        self.data
            .get(i..i.checked_add(num_channels)?)
            .map(|pixel_indices| <P as Pixel>::from_slice(pixel_indices))
    }

    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
    fn check_image_fits(width: u32, height: u32, len: usize) -> bool {
        let checked_len = Self::image_buffer_len(width, height);
        checked_len.is_some_and(|min_len| min_len <= len)
    }

    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
    fn image_buffer_len(width: u32, height: u32) -> Option<usize> {
        Some(<P as Pixel>::CHANNEL_COUNT as usize)
            .and_then(|size| size.checked_mul(width as usize))
            .and_then(|size| size.checked_mul(height as usize))
    }

    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
    #[inline(always)]
    fn pixel_indices(&self, x: u32, y: u32) -> Option<Range<usize>> {
        if x >= self.width || y >= self.height {
            return None;
        }
        Some(self.pixel_indices_unchecked(x, y))
    }

    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
    #[inline(always)]
    fn pixel_indices_unchecked(&self, x: u32, y: u32) -> Range<usize> {
        let no_channels = usize::from(<P as Pixel>::CHANNEL_COUNT);
        let y = usize::try_from(y).unwrap_or(usize::MAX);
        let x = usize::try_from(x).unwrap_or(usize::MAX);
        let width = usize::try_from(self.width).unwrap_or(usize::MAX);
        let min_index = y
            .saturating_mul(width)
            .saturating_add(x)
            .saturating_mul(no_channels);
        let max_index = min_index.saturating_add(no_channels);
        min_index..max_index
    }
}

// Mutable pixel access
impl<P, Container> ImageBuffer<P, Container>
where
    P: Pixel,
    Container: Deref<Target = [P::Subpixel]> + DerefMut,
{
    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
    fn inner_pixels_mut(&mut self) -> &mut [P::Subpixel] {
        self.invalidate_hidden_pixel_lanes();
        let len = Self::image_buffer_len(self.width, self.height).unwrap_or(0);
        &mut self.data[..len]
    }

    // Generic mutable escapes invalidate retained physical lanes: this helper
    // backs pixels_mut and its enumerator; rows_mut, get_pixel_mut and its
    // checked variant invalidate directly; DerefMut covers raw slices and
    // IndexMut. GenericImage::put_pixel reaches get_pixel_mut. The private
    // logical pixel writer in buffer/mutable.rs is the only writer that
    // bypasses invalidation; DynamicImage::put_pixel updates its lane sidecar.
    // TODO(pillow-rs#3ptb): keep downstream Paste/Histogram outcomes in CPU
    // parity; this mode-free buffer cannot infer Pillow's physical lanes.
    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
    fn invalidate_hidden_pixel_lanes(&mut self) {
        self.hidden_pixel_lanes = None;
    }

    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
    /// Returns an iterator over the mutable pixels of this image.
    pub fn pixels_mut(&mut self) -> PixelsMut<'_, P> {
        PixelsMut {
            chunks: self
                .inner_pixels_mut()
                .chunks_exact_mut(<P as Pixel>::CHANNEL_COUNT as usize),
        }
    }

    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
    /// Returns an iterator over the mutable rows of this image.
    pub fn rows_mut(&mut self) -> RowsMut<'_, P> {
        self.invalidate_hidden_pixel_lanes();
        RowsMut::with_image(&mut self.data, self.width, self.height)
    }

    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
    /// Enumerates over the pixels of the image.
    pub fn enumerate_pixels_mut(&mut self) -> EnumeratePixelsMut<'_, P> {
        let width = self.width;
        EnumeratePixelsMut {
            pixels: self.pixels_mut(),
            x: 0,
            y: 0,
            width,
        }
    }

    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
    /// Enumerates over the rows of the image.
    pub fn enumerate_rows_mut(&mut self) -> EnumerateRowsMut<'_, P> {
        let width = self.width;
        EnumerateRowsMut {
            rows: self.rows_mut(),
            y: 0,
            width,
        }
    }

    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
    /// Gets a reference to the mutable pixel at location `(x, y)`.
    #[inline]
    #[track_caller]
    pub fn get_pixel_mut(&mut self, x: u32, y: u32) -> &mut P {
        let pixel_indices = match self.pixel_indices(x, y) {
            None => {
                panic!(
                    "Image index {:?} out of bounds {:?}",
                    (x, y),
                    (self.width, self.height)
                )
            }
            Some(pixel_indices) => pixel_indices,
        };
        self.invalidate_hidden_pixel_lanes();
        <P as Pixel>::from_slice_mut(&mut self.data[pixel_indices])
    }

    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
    /// Gets a reference to the mutable pixel at location `(x, y)` or returns
    /// `None` if the index is out of the bounds `(width, height)`.
    pub fn get_pixel_mut_checked(&mut self, x: u32, y: u32) -> Option<&mut P> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let num_channels = <P as Pixel>::CHANNEL_COUNT as usize;
        let i = (y as usize)
            .saturating_mul(self.width as usize)
            .saturating_add(x as usize)
            .saturating_mul(num_channels);

        let range = i..i.checked_add(num_channels)?;
        self.data.get(range.clone())?;
        self.invalidate_hidden_pixel_lanes();
        self.data
            .get_mut(range)
            .map(|pixel_indices| <P as Pixel>::from_slice_mut(pixel_indices))
    }

    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
    /// Puts a pixel at location `(x, y)`.
    ///
    /// # Panics
    ///
    /// Panics if `(x, y)` is out of the bounds `(width, height)`.
    #[inline]
    #[track_caller]
    pub fn put_pixel(&mut self, x: u32, y: u32, pixel: P) {
        *self.get_pixel_mut(x, y) = pixel;
    }
}

// Vec-backed buffer implementation
impl<P: Pixel> ImageBuffer<P, Vec<P::Subpixel>> {
    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
    fn zero_hidden_pixel_lanes(width: u32, height: u32) -> Option<HiddenPixelLanes> {
        if std::mem::size_of::<P::Subpixel>() != std::mem::size_of::<u8>() {
            return None;
        }
        let lane_count = match P::CHANNEL_COUNT {
            2 => 2,
            3 => 1,
            _ => return None,
        };
        let pixel_count = (width as usize).checked_mul(height as usize)?;
        if pixel_count == 0 {
            return None;
        }
        HiddenPixelLanes::constant(lane_count, pixel_count, [0; 2])
    }

    // VERIFY: source=reviewed@2026-12-06; parity=pending; benchmark=pending
    /// Allocates a zeroed image buffer while reporting reservation failures.
    pub(crate) fn try_new(width: u32, height: u32) -> Result<Self, PilError> {
        let Some(size) = Self::image_buffer_len(width, height) else {
            return Err(PilError::MemoryError(
                "image buffer length overflows usize".into(),
            ));
        };
        let mut data = Vec::new();
        data.try_reserve_exact(size)
            .map_err(|error| PilError::MemoryError(error.to_string()))?;
        data.resize(size, P::Subpixel::DEFAULT_MIN_VALUE);
        Ok(ImageBuffer {
            data,
            width,
            height,
            _phantom: PhantomData,
            hidden_pixel_lanes: Self::zero_hidden_pixel_lanes(width, height),
        })
    }

    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
    /// Creates a new image buffer based on a `Vec<P::Subpixel>`.
    ///
    /// All pixels have a value of zero.
    ///
    /// # Panics
    ///
    /// Panics when the resulting image is larger than the maximum size of a vector.
    #[must_use]
    pub fn new(width: u32, height: u32) -> ImageBuffer<P, Vec<P::Subpixel>> {
        let Some(size) = Self::image_buffer_len(width, height) else {
            panic!("Buffer length in `ImageBuffer::new` overflows usize");
        };
        ImageBuffer {
            data: vec![P::Subpixel::DEFAULT_MIN_VALUE; size],
            width,
            height,
            _phantom: PhantomData,
            hidden_pixel_lanes: Self::zero_hidden_pixel_lanes(width, height),
        }
    }

    /// Copies selected pixels from a same-mode source into a clipped region.
    ///
    /// The mask is indexed in source row-major order. This copies native
    /// samples directly and leaves omitted physical lanes to the DynamicImage
    /// owner, which has the exact mode identity needed to merge them.
    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
    pub(crate) fn copy_masked_region_from(
        &mut self,
        source: &Self,
        x: u32,
        y: u32,
        mask: &[u8],
    ) -> bool {
        let Some(source_pixels) = (source.width as usize).checked_mul(source.height as usize)
        else {
            return false;
        };
        if mask.len() != source_pixels
            || x > self.width
            || y > self.height
            || source.width > self.width - x
            || source.height > self.height - y
        {
            return false;
        }
        let channels = usize::from(P::CHANNEL_COUNT);
        let Some(source_row_len) = (source.width as usize).checked_mul(channels) else {
            return false;
        };
        let Some(destination_row_len) = (self.width as usize).checked_mul(channels) else {
            return false;
        };
        for source_y in 0..source.height as usize {
            let mut source_x = 0;
            while source_x < source.width as usize {
                while source_x < source.width as usize
                    && mask[source_y * source.width as usize + source_x] == 0
                {
                    source_x += 1;
                }
                let run_start = source_x;
                while source_x < source.width as usize
                    && mask[source_y * source.width as usize + source_x] != 0
                {
                    source_x += 1;
                }
                if run_start == source_x {
                    continue;
                }
                let byte_count = (source_x - run_start) * channels;
                let source_start = source_y * source_row_len + run_start * channels;
                let destination_start = (y as usize + source_y) * destination_row_len
                    + (x as usize + run_start) * channels;
                self.data[destination_start..destination_start + byte_count]
                    .copy_from_slice(&source.data[source_start..source_start + byte_count]);
            }
        }
        true
    }

    // VERIFY: source=reviewed@2026-12-07; allocation=fallible; parity=pending; benchmark=pending
    /// Constructs a new `ImageBuffer` by copying a pixel and reports allocation
    /// or buffer-length failures to the caller.
    ///
    /// # Errors
    ///
    /// Returns [`PilError::MemoryError`] when the image extent overflows or the
    /// backing vector cannot be reserved.
    ///
    /// # Panics
    ///
    /// Panics if the pixel type reports zero channels.
    pub fn try_from_pixel(
        width: u32,
        height: u32,
        pixel: P,
    ) -> Result<ImageBuffer<P, Vec<P::Subpixel>>, PilError> {
        let size = Self::image_buffer_len(width, height)
            .ok_or_else(|| PilError::MemoryError("image buffer length overflows usize".into()))?;
        let channels = usize::from(P::CHANNEL_COUNT);
        // Preserve the malformed Pixel contract rejected by the infallible
        // constructor, including for empty images.
        assert!(channels != 0, "chunk size must be non-zero");
        let mut data = Vec::new();
        data.try_reserve_exact(size)
            .map_err(|error| PilError::MemoryError(error.to_string()))?;
        if size != 0 {
            data.resize(channels, P::Subpixel::DEFAULT_MIN_VALUE);
            *P::from_slice_mut(&mut data) = pixel;
            while data.len() < size {
                let additional = data.len().min(size - data.len());
                data.extend_from_within(..additional);
            }
        }
        Ok(ImageBuffer {
            data,
            width,
            height,
            _phantom: PhantomData,
            hidden_pixel_lanes: None,
        })
    }

    // VERIFY: source=reviewed@2026-12-07; allocation=infallible-wrapper; parity=pending; benchmark=pending
    /// Constructs a new `ImageBuffer` by copying a pixel.
    ///
    /// # Panics
    ///
    /// Panics when the resulting image is larger than the maximum size of a
    /// vector or its allocation fails. Use [`ImageBuffer::try_from_pixel`] to
    /// handle allocation errors.
    pub fn from_pixel(width: u32, height: u32, pixel: P) -> ImageBuffer<P, Vec<P::Subpixel>> {
        if Self::image_buffer_len(width, height).is_none() {
            panic!("Buffer length in `ImageBuffer::new` overflows usize");
        }
        Self::try_from_pixel(width, height, pixel).unwrap_or_else(|error| panic!("{error}"))
    }

    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
    /// Constructs a new `ImageBuffer` by repeated application of the supplied function.
    ///
    /// # Panics
    ///
    /// Panics when the resulting image is larger than the maximum size of a vector.
    pub fn from_fn<F>(width: u32, height: u32, mut f: F) -> ImageBuffer<P, Vec<P::Subpixel>>
    where
        F: FnMut(u32, u32) -> P,
    {
        let mut buf = ImageBuffer::new(width, height);
        for (x, y, p) in buf.enumerate_pixels_mut() {
            *p = f(x, y);
        }
        buf
    }

    /// Creates an image buffer out of an existing buffer.
    /// Returns None if the buffer is not big enough.
    #[must_use]
    pub fn from_vec(
        width: u32,
        height: u32,
        buf: Vec<P::Subpixel>,
    ) -> Option<ImageBuffer<P, Vec<P::Subpixel>>> {
        ImageBuffer::from_raw(width, height, buf)
    }

    /// Consumes the image buffer and returns the underlying data as an owned buffer.
    #[must_use]
    pub fn into_vec(self) -> Vec<P::Subpixel> {
        self.into_raw()
    }
}

// Default
impl<P, Container> Default for ImageBuffer<P, Container>
where
    P: Pixel,
    Container: Default,
{
    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
    fn default() -> Self {
        Self {
            width: 0,
            height: 0,
            _phantom: PhantomData,
            data: Default::default(),
            hidden_pixel_lanes: None,
        }
    }
}

// Deref
impl<P, Container> Deref for ImageBuffer<P, Container>
where
    P: Pixel,
    Container: Deref<Target = [P::Subpixel]>,
{
    type Target = [P::Subpixel];

    fn deref(&self) -> &<Self as Deref>::Target {
        &self.data
    }
}

impl<P, Container> DerefMut for ImageBuffer<P, Container>
where
    P: Pixel,
    Container: Deref<Target = [P::Subpixel]> + DerefMut,
{
    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
    fn deref_mut(&mut self) -> &mut <Self as Deref>::Target {
        self.invalidate_hidden_pixel_lanes();
        &mut self.data
    }
}

// Index<(u32, u32)>
impl<P, Container> Index<(u32, u32)> for ImageBuffer<P, Container>
where
    P: Pixel,
    Container: Deref<Target = [P::Subpixel]>,
{
    type Output = P;

    fn index(&self, (x, y): (u32, u32)) -> &P {
        self.get_pixel(x, y)
    }
}

impl<P, Container> IndexMut<(u32, u32)> for ImageBuffer<P, Container>
where
    P: Pixel,
    Container: Deref<Target = [P::Subpixel]> + DerefMut,
{
    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
    fn index_mut(&mut self, (x, y): (u32, u32)) -> &mut P {
        self.get_pixel_mut(x, y)
    }
}

// Clone
impl<P, Container> Clone for ImageBuffer<P, Container>
where
    P: Pixel,
    Container: Deref<Target = [P::Subpixel]> + Clone,
{
    // VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=pending
    fn clone(&self) -> ImageBuffer<P, Container> {
        ImageBuffer {
            data: self.data.clone(),
            width: self.width,
            height: self.height,
            _phantom: PhantomData,
            hidden_pixel_lanes: self.hidden_pixel_lanes.clone(),
        }
    }

    // VERIFY: source=reviewed@2026-12-12; parity=pending; benchmark=pending
    fn clone_from(&mut self, source: &Self) {
        self.data.clone_from(&source.data);
        self.width = source.width;
        self.height = source.height;
        self.hidden_pixel_lanes
            .clone_from(&source.hidden_pixel_lanes);
    }
}

impl<P> ImageBuffer<P, Vec<P::Subpixel>>
where
    P: Pixel,
    P::Subpixel: Copy,
{
    /// Clones owned samples and hidden physical lanes with fallible allocation.
    // VERIFY: source=reviewed@2026-12-12; allocation=fallible; parity=pending; benchmark=pending
    pub(crate) fn try_clone_owned(&self) -> Result<Self, PilError> {
        let mut data = Vec::new();
        data.try_reserve_exact(self.data.len())
            .map_err(|error| PilError::MemoryError(error.to_string()))?;
        data.extend_from_slice(&self.data);
        let hidden_pixel_lanes = self
            .hidden_pixel_lanes
            .as_ref()
            .map(HiddenPixelLanes::try_clone)
            .transpose()?;
        Ok(Self {
            width: self.width,
            height: self.height,
            _phantom: PhantomData,
            data,
            hidden_pixel_lanes,
        })
    }
}

// GenericImageView
impl<P, Container> GenericImageView for ImageBuffer<P, Container>
where
    P: Pixel,
    Container: Deref<Target = [P::Subpixel]>,
{
    type Pixel = P;

    fn dimensions(&self) -> (u32, u32) {
        self.dimensions()
    }

    fn get_pixel(&self, x: u32, y: u32) -> P {
        *self.get_pixel(x, y)
    }
}

// GenericImage
impl<P, Container> GenericImage for ImageBuffer<P, Container>
where
    P: Pixel,
    Container: Deref<Target = [P::Subpixel]> + DerefMut,
{
    // VERIFY: source=reviewed@2026-11-30; parity=pending; benchmark=pending
    fn put_pixel(&mut self, x: u32, y: u32, pixel: P) {
        *self.get_pixel_mut(x, y) = pixel;
    }
}

// ---------------------------------------------------------------------------
// Type aliases
// ---------------------------------------------------------------------------

/// Sendable RGB image buffer (8-bit per channel).
pub type RgbImage = ImageBuffer<Rgb<u8>, Vec<u8>>;

/// Sendable RGBA image buffer (8-bit per channel).
pub type RgbaImage = ImageBuffer<Rgba<u8>, Vec<u8>>;

/// Sendable grayscale image buffer (8-bit).
pub type GrayImage = ImageBuffer<Luma<u8>, Vec<u8>>;

/// Sendable grayscale + alpha channel image buffer (8-bit).
pub type GrayAlphaImage = ImageBuffer<LumaA<u8>, Vec<u8>>;

/// Sendable native unsigned 16-bit grayscale image buffer.
pub type Luma16Image = ImageBuffer<Luma<u16>, Vec<u16>>;

/// Sendable 32-bit float RGB image buffer.
pub type Rgb32FImage = ImageBuffer<Rgb<f32>, Vec<f32>>;

/// Sendable 32-bit float RGBA image buffer.
pub type Rgba32FImage = ImageBuffer<Rgba<f32>, Vec<f32>>;

// ---------------------------------------------------------------------------
// ConvertBuffer trait
// ---------------------------------------------------------------------------

/// Provides color conversions for whole image buffers.
pub trait ConvertBuffer<T> {
    /// Converts `self` to a buffer of type T.
    fn convert(&self) -> T;
}

// VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
fn convert_pixels<FromType, ToType, Container>(
    source: &ImageBuffer<FromType, Container>,
    output: &mut ImageBuffer<ToType, Vec<ToType::Subpixel>>,
) where
    FromType: Pixel,
    Container: Deref<Target = [FromType::Subpixel]>,
    ToType: Pixel + FromColor<FromType>,
{
    for (destination, source_pixel) in output.pixels_mut().zip(source.pixels()) {
        destination.copy_from_color(source_pixel);
    }
}

impl<Container, FromType: Pixel, ToType: Pixel>
    ConvertBuffer<ImageBuffer<ToType, Vec<ToType::Subpixel>>> for ImageBuffer<FromType, Container>
where
    Container: Deref<Target = [FromType::Subpixel]>,
    ToType: FromColor<FromType>,
{
    // VERIFY: source=reviewed@2026-12-07; parity=pending; benchmark=pending
    fn convert(&self) -> ImageBuffer<ToType, Vec<ToType::Subpixel>> {
        let mut buffer: ImageBuffer<ToType, Vec<ToType::Subpixel>> =
            ImageBuffer::new(self.width, self.height);
        convert_pixels(self, &mut buffer);
        buffer
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------
