//! Weighted least-squares polynomial fitting, ported from Flutter's
//! `gestures/lsq_solver.dart` (itself a port of Android's `VelocityTracker`
//! solver).

/// Values below this count as zero when testing for linear dependence.
/// Flutter's `precisionErrorTolerance`.
const PRECISION_ERROR_TOLERANCE: f64 = 1e-10;

/// A polynomial fitted to data. Flutter's `PolynomialFit`.
#[derive(Clone, Debug, PartialEq)]
pub struct PolynomialFit {
    /// The coefficients, constant term first: `y = c[0] + c[1] x + c[2] x^2 ...`.
    pub coefficients: Vec<f64>,
    /// The coefficient of determination, 1 for a perfect fit.
    pub confidence: f64,
}

/// Fits a polynomial to weighted samples with a QR decomposition by the
/// Gram-Schmidt process. Flutter's `LeastSquaresSolver`.
#[derive(Clone, Copy, Debug)]
pub struct LeastSquaresSolver<'a> {
    /// The x coordinates.
    pub x: &'a [f64],
    /// The y coordinates.
    pub y: &'a [f64],
    /// The weight of each sample.
    pub w: &'a [f64],
}

/// A row-major `rows x cols` matrix.
struct Matrix {
    cols: usize,
    data: Vec<f64>,
}

impl Matrix {
    fn new(rows: usize, cols: usize) -> Self {
        Self {
            cols,
            data: vec![0.0; rows * cols],
        }
    }

    fn get(&self, row: usize, col: usize) -> f64 {
        self.data[row * self.cols + col]
    }

    fn set(&mut self, row: usize, col: usize, value: f64) {
        self.data[row * self.cols + col] = value;
    }

    fn row(&self, row: usize) -> &[f64] {
        &self.data[row * self.cols..(row + 1) * self.cols]
    }
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

fn norm(a: &[f64]) -> f64 {
    dot(a, a).sqrt()
}

impl<'a> LeastSquaresSolver<'a> {
    /// Creates a solver. The three slices must have the same length; extra
    /// elements of a longer slice are ignored.
    pub fn new(x: &'a [f64], y: &'a [f64], w: &'a [f64]) -> Self {
        Self { x, y, w }
    }

    /// Fits a polynomial of the given degree, or returns `None` when there is
    /// not enough data or the samples are linearly dependent.
    // Index loops keep the code line-for-line comparable with Flutter's.
    #[allow(clippy::needless_range_loop)]
    pub fn solve(&self, degree: usize) -> Option<PolynomialFit> {
        let m = self.x.len().min(self.y.len()).min(self.w.len());
        if degree > m {
            // Not enough data to fit a curve.
            return None;
        }
        let (x, y, w) = (&self.x[..m], &self.y[..m], &self.w[..m]);
        let n = degree + 1;

        // Expand the X vector to a matrix A, pre-multiplied by the weights.
        let mut a = Matrix::new(n, m);
        for h in 0..m {
            a.set(0, h, w[h]);
            for i in 1..n {
                a.set(i, h, a.get(i - 1, h) * x[h]);
            }
        }

        // Apply the Gram-Schmidt process to A to obtain its QR decomposition.
        // Orthonormal basis, column-major order.
        let mut q = Matrix::new(n, m);
        // Upper triangular matrix, row-major order.
        let mut r = Matrix::new(n, n);
        for j in 0..n {
            for h in 0..m {
                q.set(j, h, a.get(j, h));
            }
            for i in 0..j {
                let d = dot(q.row(j), q.row(i));
                for h in 0..m {
                    q.set(j, h, q.get(j, h) - d * q.get(i, h));
                }
            }
            let nrm = norm(q.row(j));
            if nrm < PRECISION_ERROR_TOLERANCE {
                // Vectors are linearly dependent or zero so no solution.
                return None;
            }
            let inverse_norm = 1.0 / nrm;
            for h in 0..m {
                q.set(j, h, q.get(j, h) * inverse_norm);
            }
            for i in 0..n {
                let value = if i < j { 0.0 } else { dot(q.row(j), a.row(i)) };
                r.set(j, i, value);
            }
        }

        // Solve R B = Qt W Y to find B. R is upper triangular, so work from
        // bottom-right to top-left.
        let wy: Vec<f64> = y.iter().zip(w).map(|(yv, wv)| yv * wv).collect();
        let mut coefficients = vec![0.0; n];
        for i in (0..n).rev() {
            let mut c = dot(q.row(i), &wy);
            for j in (i + 1..n).rev() {
                c -= r.get(i, j) * coefficients[j];
            }
            coefficients[i] = c / r.get(i, i);
        }

        // Coefficient of determination: 1 - (sumSquaredError / sumSquaredTotal),
        // both weighted.
        let y_mean = y.iter().sum::<f64>() / count_f64(m);
        let mut sum_squared_error = 0.0;
        let mut sum_squared_total = 0.0;
        for h in 0..m {
            let mut term = 1.0;
            let mut err = y[h] - coefficients[0];
            for &c in &coefficients[1..] {
                term *= x[h];
                err -= term * c;
            }
            sum_squared_error += w[h] * w[h] * err * err;
            let v = y[h] - y_mean;
            sum_squared_total += w[h] * w[h] * v * v;
        }
        let confidence = if sum_squared_total <= PRECISION_ERROR_TOLERANCE {
            1.0
        } else {
            1.0 - (sum_squared_error / sum_squared_total)
        };
        Some(PolynomialFit {
            coefficients,
            confidence,
        })
    }
}

/// `n` as `f64`. Sample counts are tiny, so the conversion is exact.
pub(crate) fn count_f64(n: usize) -> f64 {
    f64::from(u32::try_from(n).unwrap_or(u32::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn fits_exact_quadratic() {
        let x = [-4.0, -3.0, -2.0, -1.0, 0.0];
        let y: Vec<f64> = x.iter().map(|t| 2.0 + 3.0 * t + 0.5 * t * t).collect();
        let w = [1.0; 5];
        let fit = LeastSquaresSolver::new(&x, &y, &w).solve(2).unwrap();
        assert!(close(fit.coefficients[0], 2.0));
        assert!(close(fit.coefficients[1], 3.0));
        assert!(close(fit.coefficients[2], 0.5));
        assert!(close(fit.confidence, 1.0));
    }

    #[test]
    fn noisy_line_has_lower_confidence() {
        let x = [0.0, 1.0, 2.0, 3.0];
        let y = [0.0, 1.5, 1.5, 3.0];
        let w = [1.0; 4];
        let fit = LeastSquaresSolver::new(&x, &y, &w).solve(1).unwrap();
        assert!(fit.confidence < 1.0 && fit.confidence > 0.5);
    }

    #[test]
    fn too_little_data_has_no_solution() {
        let w = [1.0; 2];
        assert!(
            LeastSquaresSolver::new(&[0.0, 1.0], &[0.0, 1.0], &w)
                .solve(3)
                .is_none()
        );
        // Degree 2 through two points is underdetermined: linearly dependent.
        assert!(
            LeastSquaresSolver::new(&[0.0, 1.0], &[0.0, 1.0], &w)
                .solve(2)
                .is_none()
        );
        // Identical x values cannot determine a slope.
        assert!(
            LeastSquaresSolver::new(&[1.0, 1.0], &[0.0, 1.0], &w)
                .solve(1)
                .is_none()
        );
    }

    #[test]
    fn constant_data_is_fully_confident() {
        let fit = LeastSquaresSolver::new(&[0.0, 1.0, 2.0], &[5.0; 3], &[1.0; 3])
            .solve(1)
            .unwrap();
        assert!(close(fit.coefficients[0], 5.0));
        assert!(close(fit.coefficients[1], 0.0));
        assert_eq!(fit.confidence, 1.0);
    }
}
