use qol::AsA;

#[derive(Debug, Default, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Welford<T> {
    count: T,
    mean: T,
    m2: T, // Sum of squares of differences from the mean
}

impl<T> Welford<T> {
    pub fn new(count: T, mean: T, m2: T) -> Self {
        Self { count, mean, m2 }
    }
}
impl<
        T: Clone
            + core::ops::AddAssign
            + core::ops::SubAssign
            + core::ops::Sub<Output = T>
            + core::ops::Mul<Output = T>
            + core::ops::Div<Output = T>
            + std::cmp::PartialOrd,
    > Welford<T>
where
    u8: Into<T>,
{
    pub fn update(&mut self, x: T) {
        self.count += 1_u8.as_a::<T>();
        if self.mean <= x {
            let delta = x.clone() - self.mean.clone();
            self.mean += delta.clone() / self.count.clone();
            let delta2 = x - self.mean.clone();
            self.m2 += delta * delta2;
        } else {
            let delta = self.mean.clone() - x.clone();
            self.mean -= delta.clone() / self.count.clone();
            let delta2 = self.mean.clone() - x;
            self.m2 += delta * delta2;
        }
    }

    /*
    the other version should be functinaly equalant but avoid the subtraction with overflow then T is unsighed
        pub fn update(&mut self, x: T) {
            self.count += 1_u8.as_a::<T>();
            let delta = x.clone() - self.mean.clone();
            self.mean += delta.clone() / self.count.clone();
            let delta2 = x - self.mean.clone();
            self.m2 += delta * delta2;
        }
    */
}
impl<T: Clone> Welford<T> {
    pub fn mean(&self) -> T {
        self.mean.clone()
    }
}
impl<
        T: Clone + core::cmp::PartialOrd + core::ops::Sub<Output = T> + core::ops::Div<Output = T>,
    > Welford<T>
where
    u8: Into<T>,
{
    pub fn sample_variance(&self) -> Option<T> {
        if self.count < 2_u8.as_a::<T>() {
            None
        } else {
            Some(self.m2.clone() / (self.count.clone() - 1_u8.as_a::<T>()))
        }
    }

    pub fn population_variance(&self) -> T {
        if self.count == 0_u8.as_a::<T>() {
            0.into()
        } else {
            self.m2.clone() / self.count.clone()
        }
    }
}
impl<
        T: Into<f64>
            + Clone
            + core::cmp::PartialOrd
            + core::ops::Sub<Output = T>
            + core::ops::Div<Output = T>,
    > Welford<T>
where
    u8: Into<T>,
    f64: TryInto<T>,
{
    pub fn standard_deviation(&self) -> Option<f64> {
        Some(self.sample_variance()?.as_a::<f64>().sqrt())
    }
}
