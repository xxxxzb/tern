use super::Planes;

const NV12: i32 = 24;
const NV21: i32 = 25;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Plane {
	offset: u64,
	row:    u32,
	pixel:  u32,
}

#[repr(C)]
#[derive(Default)]
pub struct Layout {
	pub count: u32,
	planes:    [Plane; 4],
}

impl Layout {
	pub fn packed(stride: u32, height: u32) -> Self {
		Self {
			count:  2,
			planes: [
				Plane { offset: 0, row: stride, pixel: 1 },
				Plane { offset: u64::from(stride) * u64::from(height), row: stride, pixel: 2 },
				Plane::default(),
				Plane::default(),
			],
		}
	}

	pub fn decode<'a>(
		&self,
		data: &'a [u8],
		width: u32,
		height: u32,
		format: i32,
	) -> Option<Planes<'a>> {
		let [y, uv, ..] = self.planes;
		if self.count < 2
			|| width == 0
			|| height == 0
			|| !width.is_multiple_of(2)
			|| y.row < width
			|| uv.row < width
		{
			return None;
		}
		let y_start = usize::try_from(y.offset).ok()?;
		let uv_start = usize::try_from(uv.offset).ok()?;
		let end = |start: usize, row: u32, rows: u32| {
			start
				.checked_add(((rows - 1) as usize).checked_mul(row as usize)?)?
				.checked_add(width as usize)
		};
		let luma = data.get(y_start..end(y_start, y.row, height)?)?;
		if uv_start < y_start.checked_add(luma.len())? {
			return None;
		}
		let chroma = data.get(uv_start..end(uv_start, uv.row, height.div_ceil(2))?)?;
		let (u, v) = match format {
			NV12 => (chroma, &chroma[1..]),
			NV21 => (&chroma[1..], chroma),
			_ => return None,
		};
		Some(Planes {
			width,
			height,
			y: luma,
			y_row: y.row as usize,
			u,
			v,
			uv_row: uv.row as usize,
			uv_pixel: 2,
		})
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::camera::{CameraConfig, Crop, frame};

	#[test]
	fn packed_preview_crops_away_row_padding() {
		let bytes = [1, 2, 3, 4, 0, 0, 5, 6, 7, 8, 0, 0, 128, 128, 128, 128];
		let layout = Layout::packed(6, 2);
		let config =
			CameraConfig { crop: Crop::CenterSquare, max_side: 2, luma: true, rgba: true };
		let cropped = frame(&layout.decode(&bytes, 4, 2, NV21).unwrap(), 90, config);
		assert_eq!(cropped.luma, [6, 2, 7, 3]);
		assert_eq!(&cropped.rgba[..4], &[6, 6, 6, 255]);
		assert!(layout.decode(&bytes, 4, 2, 0).is_none());
	}

	#[test]
	fn padded_chroma_and_luma_turn_together() {
		let layout = Layout {
			count:  2,
			planes: [
				Plane { offset: 1, row: 3, pixel: 1 },
				Plane { offset: 14, row: 4, pixel: 2 },
				Plane::default(),
				Plane::default(),
			],
		};
		let mut bytes = [0, 76, 76, 0, 76, 76, 0, 29, 29, 0, 29, 29, 0, 0, 85, 255, 0, 0, 255, 107];
		let config =
			CameraConfig { crop: Crop::Full, max_side: 4, luma: true, rgba: true };
		for format in [NV12, NV21] {
			let picture = frame(&layout.decode(&bytes, 2, 4, format).unwrap(), 90, config);
			assert_eq!(picture.luma, [29, 29, 76, 76, 29, 29, 76, 76]);
			assert_eq!(&picture.rgba[..4], &[0, 0, 254, 255]);
			assert_eq!(&picture.rgba[12..16], &[254, 0, 0, 255]);
			bytes.swap(14, 15);
			bytes.swap(18, 19);
		}
		assert!(layout.decode(&bytes[..19], 2, 4, NV21).is_none());
	}
}
