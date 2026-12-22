//! Abstract data types.

use crate::{Secret, StrongSecret, ZeroizableSecret};

/// A secret type that names its masking strategy.
///
/// Lets generic code that holds some secret type ask which [`Strategy`](crate::Strategy) masks
/// it.
///
/// # Example
///
/// ```
/// use hyperswitch_masking::{MaskedWith, Secret, StrongSecret, WithType, WithoutType};
///
/// fn strategy_name<T: MaskedWith>(_secret: &T) -> &'static str {
///     std::any::type_name::<T::Strategy>()
/// }
///
/// let pin: Secret<u64, WithoutType> = Secret::new(1234);
/// assert_eq!(strategy_name(&pin), std::any::type_name::<WithoutType>());
///
/// let key: StrongSecret<u64> = StrongSecret::new(5678);
/// assert_eq!(strategy_name(&key), std::any::type_name::<WithType>());
/// ```
pub trait MaskedWith {
    /// The masking strategy of the secret.
    type Strategy;
}

impl<S, I> MaskedWith for Secret<S, I>
where
    I: crate::Strategy<S>,
{
    type Strategy = I;
}

impl<S, I> MaskedWith for StrongSecret<S, I>
where
    S: ZeroizableSecret,
{
    type Strategy = I;
}

/// Interface to expose a reference to an inner secret
pub trait PeekInterface<S> {
    /// Only method providing access to the secret value.
    fn peek(&self) -> &S;

    /// Provide a mutable reference to the inner value.
    fn peek_mut(&mut self) -> &mut S;
}

/// Interface that consumes a option secret and returns the value.
pub trait ExposeOptionInterface<S> {
    /// Expose option.
    fn expose_option(self) -> S;
}

/// Interface that consumes a secret and returns the inner value.
pub trait ExposeInterface<S> {
    /// Consume the secret and return the inner value
    fn expose(self) -> S;
}

impl<S, I> ExposeOptionInterface<Option<S>> for Option<Secret<S, I>>
where
    S: Clone,
    I: crate::Strategy<S>,
{
    fn expose_option(self) -> Option<S> {
        self.map(ExposeInterface::expose)
    }
}

impl<S, I> ExposeInterface<S> for Secret<S, I>
where
    I: crate::Strategy<S>,
{
    fn expose(self) -> S {
        self.inner_secret
    }
}

/// Interface that consumes a secret and converts it to a secret with a different masking strategy.
pub trait SwitchStrategy<FromStrategy, ToStrategy> {
    /// The type returned by `switch_strategy()`.
    type Output;

    /// Consumes the secret and converts it to a secret with a different masking strategy.
    fn switch_strategy(self) -> Self::Output;
}

impl<S, FromStrategy, ToStrategy> SwitchStrategy<FromStrategy, ToStrategy>
    for Secret<S, FromStrategy>
where
    FromStrategy: crate::Strategy<S>,
    ToStrategy: crate::Strategy<S>,
{
    type Output = Secret<S, ToStrategy>;

    fn switch_strategy(self) -> Self::Output {
        Secret::new(self.inner_secret)
    }
}
