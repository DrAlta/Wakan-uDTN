/*
we should redo the node interface to be like the following to allow multiple transceivers:
```
trait Transceiver<const ID: u8, Packet> {
    fn tick(
        &mut self,
        received: &[Arc<Packet>],      // Use a slice for better flexibility
        transmit: &mut Vec<Arc<Packet>>, // Keep &mut Vec for memory reuse
        now: Time
    );
}
```
this makes the proprigater harder as it has to be away of what `ID`s the node's trancseviers are on
*/
pub mod bubble_bucket;
pub mod detect_cycles;
mod exponentially_weighted_moving_average;
pub use exponentially_weighted_moving_average::ExponentiallyWeightedMovingAverage;
pub mod frontends;
mod size_expander;
use std::collections::BTreeSet;

pub use size_expander::size_expander;
mod time_on_air;
pub use time_on_air::{Bandwidth, LoRa};
pub mod gui;
pub mod rf;
pub mod wakan;
mod welford;
pub use welford::Welford;
pub type Number = ordered_f32::OrderedF32;
pub type Set<T> = BTreeSet<T>;

#[macro_export]
macro_rules! impl_ops_via_intermediary {
    ($T:ty, $Intermediary:ty) => {
        use std::ops::{
            Add, AddAssign, Div, DivAssign, Mul, MulAssign, Neg, Rem, RemAssign, Sub, SubAssign,
        };

        impl<T> Add<T> for $T
        where
            T: Into<$Intermediary>,
            $T: Into<$Intermediary>,
            $Intermediary: Add<Output = $Intermediary>,
            $Intermediary: Into<$T>,
        {
            type Output = $T;

            fn add(self, rhs: T) -> Self::Output {
                (Into::<$Intermediary>::into(self) + rhs.into()).into()
            }
        }

        impl<T> Add<T> for &$T
        where
            T: Into<$Intermediary>,
            $T: Into<$Intermediary>,
            $Intermediary: Add<Output = $Intermediary>,
            $Intermediary: Into<$T>,
        {
            type Output = $T;

            fn add(self, rhs: T) -> Self::Output {
                (Into::<$Intermediary>::into(self) + rhs.into()).into()
            }
        }

        impl<T> AddAssign<T> for $T
        where
            T: Into<$Intermediary>,
            $T: Into<$Intermediary>,
            $Intermediary: Add<Output = $Intermediary>,
            $Intermediary: Into<$T>,
        {
            fn add_assign(&mut self, rhs: T) {
                let x = (Into::<$Intermediary>::into(self.clone()) + rhs.into()).into();
                let _ = std::mem::replace(self, x);
            }
        }

        impl<T> Div<T> for $T
        where
            T: Into<$Intermediary>,
            $T: Into<$Intermediary>,
            $Intermediary: Div<Output = $Intermediary>,
            $Intermediary: Into<$T>,
        {
            type Output = $T;

            fn div(self, rhs: T) -> Self::Output {
                (Into::<$Intermediary>::into(self) / rhs.into()).into()
            }
        }

        impl<T> Div<T> for &$T
        where
            T: Into<$Intermediary>,
            $T: Into<$Intermediary>,
            $Intermediary: Div<Output = $Intermediary>,
            $Intermediary: Into<$T>,
        {
            type Output = $T;

            fn div(self, rhs: T) -> Self::Output {
                (Into::<$Intermediary>::into(self) / rhs.into()).into()
            }
        }

        impl<T> DivAssign<T> for $T
        where
            T: Into<$Intermediary>,
            $T: Into<$Intermediary>,
            $Intermediary: Div<Output = $Intermediary>,
            $Intermediary: Into<$T>,
        {
            fn div_assign(&mut self, rhs: T) {
                let x = (Into::<$Intermediary>::into(self.clone()) / rhs.into()).into();
                let _ = std::mem::replace(self, x);
            }
        }

        impl<T> Mul<T> for $T
        where
            T: Into<$Intermediary>,
            $T: Into<$Intermediary>,
            $Intermediary: Mul<Output = $Intermediary>,
            $Intermediary: Into<$T>,
        {
            type Output = $T;

            fn mul(self, rhs: T) -> Self::Output {
                (Into::<$Intermediary>::into(self) * rhs.into()).into()
            }
        }

        impl<T> Mul<T> for &$T
        where
            T: Into<$Intermediary>,
            $T: Into<$Intermediary>,
            $Intermediary: Mul<Output = $Intermediary>,
            $Intermediary: Into<$T>,
        {
            type Output = $T;

            fn mul(self, rhs: T) -> Self::Output {
                (Into::<$Intermediary>::into(self) * rhs.into()).into()
            }
        }

        impl<T> MulAssign<T> for $T
        where
            T: Into<$Intermediary>,
            $T: Into<$Intermediary>,
            $Intermediary: Mul<Output = $Intermediary>,
            $Intermediary: Into<$T>,
        {
            fn mul_assign(&mut self, rhs: T) {
                let x = (Into::<$Intermediary>::into(self.clone()) * rhs.into()).into();
                let _ = std::mem::replace(self, x);
            }
        }

        impl Neg for $T {
            type Output = $T;

            fn neg(self) -> Self::Output {
                Into::<$Intermediary>::into(self).neg().into()
            }
        }

        impl Neg for &$T {
            type Output = $T;

            fn neg(self) -> Self::Output {
                Into::<$Intermediary>::into(self).neg().into()
            }
        }

        impl<T> Rem<T> for $T
        where
            T: Into<$Intermediary>,
            $T: Into<$Intermediary>,
            $Intermediary: Rem<Output = $Intermediary>,
            $Intermediary: Into<$T>,
        {
            type Output = $T;

            fn rem(self, rhs: T) -> Self::Output {
                (Into::<$Intermediary>::into(self) % rhs.into()).into()
            }
        }

        impl<T> Rem<T> for &$T
        where
            T: Into<$Intermediary>,
            $T: Into<$Intermediary>,
            $Intermediary: Rem<Output = $Intermediary>,
            $Intermediary: Into<$T>,
        {
            type Output = $T;

            fn rem(self, rhs: T) -> Self::Output {
                (Into::<$Intermediary>::into(self) % rhs.into()).into()
            }
        }

        impl<T> RemAssign<T> for $T
        where
            T: Into<$Intermediary>,
            $T: Into<$Intermediary>,
            $Intermediary: Rem<Output = $Intermediary>,
            $Intermediary: Into<$T>,
        {
            fn rem_assign(&mut self, rhs: T) {
                let x = (Into::<$Intermediary>::into(self.clone()) % rhs.into()).into();
                let _ = std::mem::replace(self, x);
            }
        }

        impl<T> Sub<T> for $T
        where
            T: Into<$Intermediary>,
            $T: Into<$Intermediary>,
            $Intermediary: Sub<Output = $Intermediary>,
            $Intermediary: Into<$T>,
        {
            type Output = $T;

            fn sub(self, rhs: T) -> Self::Output {
                (Into::<$Intermediary>::into(self) - rhs.into()).into()
            }
        }

        impl<T> Sub<T> for &$T
        where
            T: Into<$Intermediary>,
            $T: Into<$Intermediary>,
            $Intermediary: Sub<Output = $Intermediary>,
            $Intermediary: Into<$T>,
        {
            type Output = $T;

            fn sub(self, rhs: T) -> Self::Output {
                (Into::<$Intermediary>::into(self) - rhs.into()).into()
            }
        }

        impl<T> SubAssign<T> for $T
        where
            T: Into<$Intermediary>,
            $T: Into<$Intermediary>,
            $Intermediary: Sub<Output = $Intermediary>,
            $Intermediary: Into<$T>,
        {
            fn sub_assign(&mut self, rhs: T) {
                let x = (Into::<$Intermediary>::into(self.clone()) - rhs.into()).into();
                let _ = std::mem::replace(self, x);
            }
        }
    };
}
