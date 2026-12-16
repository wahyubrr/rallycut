// 960 = 15 * 64. Transform 15 interleaved subsequences with radix-2
// butterflies, then combine only the frequency bins the detector needs.
type Complex = (f64, f64);
fn mul((a, b): Complex, (c, d): Complex) -> Complex {
    (a * c - b * d, a * d + b * c)
}
pub struct Spectrum {
    roots: Vec<Complex>,
}
impl Spectrum {
    pub fn new() -> Self {
        let roots = (0..960)
            .map(|i| {
                let (s, c) = (-std::f64::consts::TAU * i as f64 / 960.).sin_cos();
                (c, s)
            })
            .collect();
        Self { roots }
    }
    pub fn measure(&self, x: &[f32]) -> [f64; 5] {
        let mut rows = [[(0., 0.); 64]; 15];
        for (j, row) in rows.iter_mut().enumerate() {
            for i in 0..64usize {
                row[i.reverse_bits() >> (usize::BITS - 6)].0 = x[15 * i + j] as f64;
            }
            for width in [2, 4, 8, 16, 32, 64] {
                for chunk in row.chunks_exact_mut(width) {
                    for k in 0..width / 2 {
                        let u = chunk[k];
                        let v = mul(chunk[k + width / 2], self.roots[k * 960 / width]);
                        chunk[k] = (u.0 + v.0, u.1 + v.1);
                        chunk[k + width / 2] = (u.0 - v.0, u.1 - v.1);
                    }
                }
            }
        }
        let mut energy = [0.; 5];
        for (band, bins) in [2..6, 6..15, 15..40, 40..100, 100..200]
            .into_iter()
            .enumerate()
        {
            for k in bins {
                let mut sum = (0., 0.);
                for (j, row) in rows.iter().enumerate() {
                    let (a, b) = mul(row[k % 64], self.roots[(j * k) % 960]);
                    sum.0 += a;
                    sum.1 += b;
                }
                energy[band] += sum.0 * sum.0 + sum.1 * sum.1;
            }
        }
        energy.map(|e| 20. * (e.sqrt() + 0.001).log10())
    }
}
