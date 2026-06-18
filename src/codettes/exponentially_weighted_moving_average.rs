use crate::wakan_sim::Time;

type T = Time;
pub struct ExponentiallyWeightedMovingAverage<const NUMER: T, const DENOM: T> {
    moving_average: T,
}

impl<
        /*T: core::ops::Add + core::ops::Sub + core::ops::Mul + core::ops::Div, */
        const NUMER: T,
        const DENOM: T,
    > ExponentiallyWeightedMovingAverage<NUMER, DENOM>
{
    pub fn update(&mut self, sample: T) {
        self.moving_average =
            (NUMER * self.moving_average + sample * DENOM - sample * NUMER) / DENOM
    }
}
