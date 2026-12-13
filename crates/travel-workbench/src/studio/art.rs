//! A miniature, deterministic print engine. Coordinates are fractions of
//! the square. All material comes from math, including the vinyl grooves.
//! Only the last plate is cached. Typing, scrubbing unrelated statements
//! and moving the disc don't touch the rasterizer.
use rune::Pixels;
use std::cell::{OnceCell, RefCell};

type Rgb = [f32; 3];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ink {
    Ember,
    Glacier,
    Iris,
}

impl Ink {
    pub fn parse(name: &str) -> Self {
        match name {
            "Glacier" => Self::Glacier,
            "Iris" => Self::Iris,
            _ => Self::Ember,
        }
    }

    pub fn accent(self) -> u32 {
        match self {
            Self::Ember => 0xff7546,
            Self::Glacier => 0x5ce2ca,
            Self::Iris => 0xc79aff,
        }
    }

    fn colors(self) -> [Rgb; 8] {
        // Midnight, haze, horizon, light, penumbra, ink, rock, ice.
        match self {
            Self::Ember => [
                0x151332, 0x89304b, 0xff6434, 0xffeb9f, 0xc73532, 0x090e22, 0x412040, 0xff8f4f,
            ],
            Self::Glacier => [
                0x051c37, 0x105975, 0x24c4bd, 0xf4ffd7, 0x09739d, 0x030e22, 0x0c3855, 0x91ffd6,
            ],
            Self::Iris => [
                0x120a36, 0x4832a1, 0xef64ac, 0xffebca, 0x9d397f, 0x0b0929, 0x2c2063, 0xff90bc,
            ],
        }
        .map(rgb)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plate {
    pub ink: Ink,
    pub tilt: i32,
    pub scale: i32,
    pub relief: i32,
}

#[derive(Default)]
pub struct Press {
    last: RefCell<Option<(Plate, Pixels)>>,
    disc: OnceCell<Pixels>,
}

impl Press {
    pub fn cover(&self, plate: Plate) -> Pixels {
        let mut last = self.last.borrow_mut();
        if let Some((key, image)) = last.as_ref()
            && *key == plate
        {
            return image.clone();
        }
        let pixels = plate.paint();
        last.replace((plate, pixels.clone()));
        pixels
    }

    pub fn vinyl(&self) -> &Pixels {
        self.disc.get_or_init(vinyl)
    }
}

// The grain is stable in print space, so dragging a slider never makes
// the stars or the paper shimmer. No RNG or image files required.
fn hash(mut n: u32) -> f32 {
    n ^= n >> 16;
    n = n.wrapping_mul(0x7feb352d);
    n ^= n >> 15;
    n = n.wrapping_mul(0x846ca68b);
    (n ^ (n >> 16)) as f32 / u32::MAX as f32
}

fn rgb(hex: u32) -> Rgb {
    [
        (hex >> 16) as f32,
        ((hex >> 8) & 255) as f32,
        (hex & 255) as f32,
    ]
}

fn mix(a: Rgb, b: Rgb, v: f32) -> Rgb {
    let v = v.clamp(0., 1.);
    [
        a[0] + (b[0] - a[0]) * v,
        a[1] + (b[1] - a[1]) * v,
        a[2] + (b[2] - a[2]) * v,
    ]
}

fn noise(t: f32, seed: u32) -> f32 {
    let i = t.floor() as u32 + seed;
    let a = hash(i);
    a + (hash(i + 1) - a) * t.fract() - 0.5
}

const N: usize = 1024;
const HORIZON: f32 = 0.733;

fn raster(mut pixel: impl FnMut(f32, f32, u32) -> (Rgb, f32)) -> Pixels {
    let mut buf = vec![0u8; N * N * 4];
    for (i, p) in buf.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let x = ((i % N) as f32 + 0.5) / N as f32;
        let y = ((i / N) as f32 + 0.5) / N as f32;
        let (c, a) = pixel(x, y, i as u32);
        *p = [c[0] as u8, c[1] as u8, c[2] as u8, (a * 255.) as u8];
    }
    Pixels::from_rgba(N as u32, N as u32, buf)
}

struct Range {
    ridge: [f32; N],
    tint: Rgb,
    shade: Rgb,
}

impl Range {
    fn new(plate: &Plate, layer: usize) -> Self {
        let [_, _, sun, _, red, black, rock, light] = plate.ink.colors();
        let seed = 1138 * (layer as u32 + 1);
        let amplitude = (plate.relief as f32 + 28.) / 82.;
        let depth = layer as f32 / 5.;
        let ridge = std::array::from_fn(|i| {
            let x = i as f32 / N as f32;
            let edge = ((x - 0.54).abs() * 2.).powi(2);
            let rough = [4., 9., 22., 46., 95., 192., 392., 820.]
                .iter()
                .enumerate()
                .map(|(j, f)| noise(x * f, seed + 139 * j as u32) * 0.53_f32.powi(j as i32))
                .sum::<f32>();
            let far = HORIZON - 0.078 + depth * 0.135;
            far - amplitude * (rough * 0.094 + edge * (0.098 + depth * 0.044))
        });
        Self {
            ridge,
            tint: [
                mix(light, sun, 0.5),
                sun,
                mix(sun, red, 0.5),
                red,
                mix(red, rock, 0.47),
                rock,
            ][layer],
            shade: [
                mix(red, sun, 0.5),
                red,
                mix(red, rock, 0.4),
                mix(red, rock, 0.7),
                rock,
                black,
            ][layer],
        }
    }
}

impl Plate {
    fn paint(&self) -> Pixels {
        let [night, haze, sun, light, red, black, rock, ice] = self.ink.colors();
        let ranges: [_; 6] = std::array::from_fn(|i| Range::new(self, i));
        let radius = 0.065 + 0.00174 * self.scale as f32;
        let (sin, cos) = (self.tilt as f32).to_radians().sin_cos();
        let mut sky = vec![night; N];
        for (i, row) in sky.iter_mut().enumerate() {
            let y = i as f32 / N as f32;
            *row = if y < 0.36 {
                mix(night, haze, (y / 0.36).powi(2))
            } else if y < 0.52 {
                mix(haze, sun, (y - 0.36) / 0.16)
            } else {
                mix(sun, light, (y - 0.52) / 0.19)
            };
        }
        raster(|x, y, i| {
            let dot = hash(i);
            let grain = (dot + hash(i + 1_500_001) - 1.) * 23.;
            let dx = x - 0.54;
            let dy = y - 0.455;
            let d = (dx * dx + dy * dy).sqrt();
            let mut c = sky[i as usize / N];
            if y < HORIZON {
                // Atmospheric scattering; star field and a distant moon.
                let bloom = (1. - (d - radius).abs() * 3.7).max(0.);
                c = mix(c, ice, 0.53 * bloom * bloom);
                if dot > 0.9982 {
                    c = mix(c, light, (dot - 0.9982) * 500.);
                }
                for &(cx, cy, r) in &[(0.13, 0.369, 0.026), (0.827, 0.219, 0.009)] {
                    let u = (x - cx) / r;
                    let v = (y - cy) / r;
                    if u * u + v * v < 1. {
                        c = mix(rock, light, 0.4 + u * 0.46 + v * 0.48);
                    }
                }
                // Latitude bands on a world lit from the upper left.
                let u = dx * cos - dy * sin;
                let v = dx * sin + dy * cos;
                if d < radius {
                    let z = (1. - (d / radius).powi(2)).sqrt();
                    let latitude = 0.6 + v * 1.97 - z * 0.045;
                    let storms = noise(latitude * 23., 54) * 0.16
                        + noise(latitude * 130., 32) * 0.094
                        + noise(latitude * 520., 55) * 0.065;
                    let lit = (0.52 - 0.56 * dx / radius - 0.72 * dy / radius - 0.19 * z + storms)
                        .clamp(0., 1.);
                    c = if lit < 0.55 {
                        mix(rock, sun, lit / 0.55)
                    } else {
                        mix(sun, light, (lit - 0.55) / 0.45)
                    };
                    c = mix(c, light, (1. - z * 3.8).max(0.) * 0.84);
                }
                // Elliptical ring plane; the near half crosses the face.
                let band = (u * u + (v * 5.6).powi(2)).sqrt() / radius;
                if (d >= radius || v > 0.) && (1.29..2.49).contains(&band) {
                    let dust = 0.12 * noise(band * 105., 82);
                    let opacity = match band {
                        b if b < 1.55 => 0.18,
                        b if b < 1.65 => 0.64,
                        b if b < 1.93 => 0.92,
                        b if b < 2.01 => 0.12,
                        b if b < 2.27 => 0.66,
                        b if b < 2.3 => 0.96,
                        b if b < 2.44 => 0.,
                        _ => 0.58,
                    };
                    c = mix(
                        c,
                        mix(ice, light, 0.74 + noise(band * 42., 90) * 0.54),
                        opacity + dust,
                    );
                }
            } else {
                // A glint path on a dark lake.
                let distance = y - HORIZON;
                let ripple = hash(i / N as u32);
                let shine =
                    (dx + (ripple - 0.5) * 0.14 + noise(x * 64., i / N as u32) * 0.04).abs();
                c = mix(red, black, 0.26 + distance * 3. + ripple * 0.17);
                if shine < (0.02 + distance * 0.46) * ripple + 0.007 {
                    c = mix(sun, light, ripple - distance * 3.);
                }
            }
            if y > 0.29 {
                let xi = i as usize % N;
                for (j, range) in ranges.iter().enumerate() {
                    let depth = y - range.ridge[xi];
                    let coast = HORIZON + (j as f32 * 0.008) + hash(i / N as u32) * 0.003;
                    if depth < 0. || (y > coast && j < 5) {
                        continue;
                    }
                    let hit = (xi as i32 + ((x - 0.5) * depth * 2000.) as i32)
                        .clamp(1, N as i32 - 2) as usize;
                    let slope = (range.ridge[hit + 1] - range.ridge[hit - 1]) * dx;
                    let sunlit = (0.24 - slope * 400. - depth * 4.).clamp(0., 1.);
                    c = mix(range.shade, range.tint, sunlit);
                    if depth < 0.002 {
                        c = mix(c, ice, 0.45);
                    }
                }
                // Inky foreground headland with a rim of reflected light.
                let edge = 0.91 - 0.20 * (x - 0.34).abs() - 0.11 * (0.24 - x).max(0.)
                    + noise(x * 8., 183) * 0.05
                    + noise(x * 37., 145) * 0.017
                    + noise(x * 272., 255) * 0.007;
                if y > edge {
                    c = if y - edge < 0.003 { rock } else { black };
                }
            }
            let paper = grain
                * (if !(0.14..=0.90).contains(&y) {
                    0.62
                } else {
                    1.
                });
            (c.map(|q| q + paper), 1.)
        })
    }
}

fn vinyl() -> Pixels {
    raster(|x, y, i| {
        let (u, v) = (2. * x - 1., 2. * y - 1.);
        let r = (u * u + v * v).sqrt();
        let angle = v.atan2(u) + 1.1;
        let shine = angle.cos().powi(14) + 0.47 * (angle * 2. + 0.72).cos().powi(12);
        let grooves = 0.52 + (r * 992.).sin() * 0.20 + hash(i) * 0.22;
        let gap = [0.38, 0.53, 0.67, 0.84, 0.96, 0.99]
            .iter()
            .any(|t| (r - t).abs() < 0.006);
        let amp = if gap { 0.3 } else { grooves };
        let value = 9. + amp * (16. + shine * 88.) + if r > 0.994 { 45. } else { 0. };
        (
            [value, value + 1., value * 1.08],
            ((1. - r) * 535.).clamp(0., 1.),
        )
    })
}
