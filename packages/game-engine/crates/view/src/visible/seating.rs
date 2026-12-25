//! How many players a game has, their order, and one value for each of them.
//! The number is a fact of the game: it never changes when a player leaves
//! (CR 800.1, 800.4). CR 101.4: choices and turns go round the table to the
//! left, which is by rising seat number here.
//! https://media.wizards.com/2026/downloads/MagicCompRules%2020261106.txt
use super::*;
use serde::{Deserializer, Serializer, de::Error};
use std::{
    fmt,
    ops::{Deref, DerefMut, Index, IndexMut},
    slice::SliceIndex,
};

/// The number of players a game began with. This type alone says which counts
/// are allowed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(transparent)]
pub struct PlayerCount(u8);

impl PlayerCount {
    pub const MIN: usize = 2;
    pub const MAX: usize = 6;
    pub const fn get(self) -> usize {
        self.0 as usize
    }
}
impl TryFrom<usize> for PlayerCount {
    type Error = String;
    fn try_from(count: usize) -> Result<Self, String> {
        if (Self::MIN..=Self::MAX).contains(&count) {
            Ok(Self(count as u8))
        } else {
            Err(format!(
                "a game has {} to {} players, not {count}",
                Self::MIN,
                Self::MAX
            ))
        }
    }
}
impl<'de> Deserialize<'de> for PlayerCount {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::try_from(usize::from(u8::deserialize(deserializer)?)).map_err(D::Error::custom)
    }
}

/// The seats of one game, whether their players are still in it or not.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Seating(PlayerCount);

impl From<PlayerCount> for Seating {
    fn from(count: PlayerCount) -> Self {
        Self(count)
    }
}
impl Seating {
    /// The seating of `count` players, if a game may have so many.
    pub fn of(count: usize) -> Result<Self, String> {
        PlayerCount::try_from(count).map(Self)
    }
    pub const fn count(self) -> PlayerCount {
        self.0
    }
    #[allow(clippy::len_without_is_empty)] // No game is without players.
    pub const fn len(self) -> usize {
        self.0.get()
    }
    /// CR 800.1: a multiplayer game is one that begins with more than two.
    pub const fn multiplayer(self) -> bool {
        self.len() > 2
    }
    /// Whether `player` is a seat of this game.
    pub const fn has(self, player: PlayerId) -> bool {
        (player.0 as usize) < self.len()
    }
    /// Every seat, seat 0 first.
    pub fn all(self) -> impl ExactSizeIterator<Item = PlayerId> + DoubleEndedIterator + Clone {
        (0..self.0.0).map(PlayerId)
    }
    /// Every seat once in turn order, `first` first.
    pub fn from(
        self,
        first: PlayerId,
    ) -> impl ExactSizeIterator<Item = PlayerId> + DoubleEndedIterator + Clone {
        (0..self.0.0).map(move |n| self.at(first, n))
    }
    /// Every other seat in turn order, from `player`'s left.
    pub fn after(
        self,
        player: PlayerId,
    ) -> impl ExactSizeIterator<Item = PlayerId> + DoubleEndedIterator + Clone {
        (1..self.0.0).map(move |n| self.at(player, n))
    }
    /// The seat to `player`'s left.
    pub fn next(self, player: PlayerId) -> PlayerId {
        self.at(player, 1)
    }
    /// The seat `places` to the left of seat 0, going round again past the last.
    pub fn nth(self, places: usize) -> PlayerId {
        PlayerId((places % self.len()) as u8)
    }
    /// How many seats `to` is to the left of `from`: 0 for the same seat.
    pub fn distance(self, from: PlayerId, to: PlayerId) -> usize {
        let len = self.len();
        (usize::from(to.0) % len + len - usize::from(from.0) % len) % len
    }
    fn at(self, first: PlayerId, places: u8) -> PlayerId {
        PlayerId(((usize::from(first.0) + usize::from(places)) % self.len()) as u8)
    }
    /// Runs `read` for a save of this game: a [`Seats`] in it with another
    /// number of seats is refused, wherever it lies.
    pub fn reading<R>(self, read: impl FnOnce() -> R) -> R {
        struct Before(Option<PlayerCount>);
        impl Drop for Before {
            fn drop(&mut self) {
                READING.set(self.0);
            }
        }
        let _before = Before(READING.replace(Some(self.0)));
        read()
    }
    /// One value for each seat.
    pub fn seats<T: Default>(self, mut value: impl FnMut(PlayerId) -> T) -> Seats<T> {
        Seats {
            len: self.0.0,
            rows: std::array::from_fn(|seat| {
                if seat < self.len() {
                    value(PlayerId(seat as u8))
                } else {
                    T::default()
                }
            }),
        }
    }
}

thread_local! {
    static READING: std::cell::Cell<Option<PlayerCount>> = const { std::cell::Cell::new(None) };
}

/// One value for each seat of a game. It is never empty and has no default:
/// an empty one would answer "everyone may see this" with yes. Its wire form
/// is a plain list.
#[derive(Clone, Copy)]
pub struct Seats<T> {
    len: u8,
    // Rows from `len` on hold defaults and can't be reached.
    rows: [T; PlayerCount::MAX],
}

impl<T> Seats<T> {
    pub fn seating(&self) -> Seating {
        Seating(PlayerCount(self.len))
    }
    pub fn as_slice(&self) -> &[T] {
        &self.rows[..usize::from(self.len)]
    }
    /// Every seat with its value.
    pub fn by_seat(&self) -> impl ExactSizeIterator<Item = (PlayerId, &T)> {
        self.seating().all().zip(self.as_slice())
    }
    /// Both values of every seat. Two games' seats never go together.
    pub fn zip<'a, U>(&'a self, other: &'a Seats<U>) -> impl Iterator<Item = (&'a T, &'a U)> {
        assert_eq!(self.len, other.len, "seats of two different games");
        self.as_slice().iter().zip(other.as_slice())
    }
}
impl<T: Default> Seats<T> {
    /// One value for each seat from a list, if a game may have so many.
    pub fn from_vec(values: Vec<T>) -> Result<Self, String> {
        let seating = Seating::of(values.len())?;
        let mut values = values.into_iter();
        Ok(seating.seats(|_| values.next().expect("one value for each seat")))
    }
    pub fn map<U: Default>(self, mut change: impl FnMut(T) -> U) -> Seats<U> {
        let seating = self.seating();
        let mut rows = self.rows.into_iter();
        seating.seats(|_| change(rows.next().expect("one value for each seat")))
    }
    pub fn map_ref<U: Default>(&self, mut change: impl FnMut(&T) -> U) -> Seats<U> {
        self.seating().seats(|player| change(&self[player]))
    }
    /// The array of a caller that knows only four seats.
    pub fn four_seats(self) -> [T; 4] {
        assert_eq!(self.len, 4, "four seats");
        let mut rows = self.into_iter();
        std::array::from_fn(|_| rows.next().expect("four seats"))
    }
    /// The values, leaving a default for each seat.
    pub fn take(&mut self) -> Self {
        let empty = self.seating().seats(|_| T::default());
        std::mem::replace(self, empty)
    }
}
impl<T> Deref for Seats<T> {
    type Target = [T];
    #[inline]
    fn deref(&self) -> &[T] {
        self.as_slice()
    }
}
impl<T> DerefMut for Seats<T> {
    #[inline]
    fn deref_mut(&mut self) -> &mut [T] {
        &mut self.rows[..usize::from(self.len)]
    }
}
impl<T> Index<PlayerId> for Seats<T> {
    type Output = T;
    #[inline]
    fn index(&self, player: PlayerId) -> &T {
        &self.as_slice()[usize::from(player.0)]
    }
}
impl<T> IndexMut<PlayerId> for Seats<T> {
    #[inline]
    fn index_mut(&mut self, player: PlayerId) -> &mut T {
        &mut self.deref_mut()[usize::from(player.0)]
    }
}
impl<T, I: SliceIndex<[T]>> Index<I> for Seats<T> {
    type Output = I::Output;
    #[inline]
    fn index(&self, seat: I) -> &I::Output {
        &self.as_slice()[seat]
    }
}
impl<T, I: SliceIndex<[T]>> IndexMut<I> for Seats<T> {
    #[inline]
    fn index_mut(&mut self, seat: I) -> &mut I::Output {
        &mut self.deref_mut()[seat]
    }
}
impl<T> IntoIterator for Seats<T> {
    type Item = T;
    type IntoIter = std::iter::Take<std::array::IntoIter<T, { PlayerCount::MAX }>>;
    fn into_iter(self) -> Self::IntoIter {
        self.rows.into_iter().take(usize::from(self.len))
    }
}
impl<'a, T> IntoIterator for &'a Seats<T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.as_slice().iter()
    }
}
impl<'a, T> IntoIterator for &'a mut Seats<T> {
    type Item = &'a mut T;
    type IntoIter = std::slice::IterMut<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter_mut()
    }
}
impl<T: fmt::Debug> fmt::Debug for Seats<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.as_slice().fmt(f)
    }
}
impl<T: PartialEq> PartialEq for Seats<T> {
    fn eq(&self, other: &Self) -> bool {
        self.as_slice() == other.as_slice()
    }
}
impl<T: Eq> Eq for Seats<T> {}
impl<T: std::hash::Hash> std::hash::Hash for Seats<T> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.as_slice().hash(state);
    }
}
impl<T: PartialEq, const N: usize> PartialEq<[T; N]> for Seats<T> {
    fn eq(&self, other: &[T; N]) -> bool {
        self.as_slice() == other
    }
}
impl<T: Default, const N: usize> From<[T; N]> for Seats<T> {
    fn from(values: [T; N]) -> Self {
        const { assert!(N >= PlayerCount::MIN && N <= PlayerCount::MAX) };
        let mut values = values.into_iter();
        Seating(PlayerCount(N as u8)).seats(|_| values.next().expect("one value for each seat"))
    }
}
impl<T: Serialize> Serialize for Seats<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.as_slice().serialize(serializer)
    }
}
impl<'de, T: Deserialize<'de> + Default> Deserialize<'de> for Seats<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let seats = Self::from_vec(Vec::deserialize(deserializer)?).map_err(D::Error::custom)?;
        match READING.get() {
            Some(count) if count != seats.seating().count() => Err(D::Error::custom(format!(
                "one value for each of {} players, not {}",
                count.get(),
                seats.len()
            ))),
            _ => Ok(seats),
        }
    }
}
impl<T: schemars::JsonSchema> schemars::JsonSchema for Seats<T> {
    fn inline_schema() -> bool {
        Vec::<T>::inline_schema()
    }
    fn schema_name() -> std::borrow::Cow<'static, str> {
        Vec::<T>::schema_name()
    }
    fn schema_id() -> std::borrow::Cow<'static, str> {
        Vec::<T>::schema_id()
    }
    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        Vec::<T>::json_schema(generator)
    }
}

/// Some players of one game in an order, each at most once. Its wire form is
/// a plain list.
#[derive(Clone, Copy)]
pub struct SeatList {
    len: u8,
    players: [PlayerId; PlayerCount::MAX],
}
impl Default for SeatList {
    fn default() -> Self {
        Self {
            len: 0,
            players: [PlayerId(0); PlayerCount::MAX],
        }
    }
}
impl SeatList {
    pub fn new() -> Self {
        Self::default()
    }
    /// Adds `player` at the end. A player already listed stays where they are.
    pub fn push(&mut self, player: PlayerId) {
        if !self.contains(&player) {
            self.players[usize::from(self.len)] = player;
            self.len += 1;
        }
    }
    pub fn clear(&mut self) {
        self.len = 0;
    }
    pub fn retain(&mut self, mut keep: impl FnMut(&PlayerId) -> bool) {
        *self = self.iter().copied().filter(|player| keep(player)).collect();
    }
}
impl FromIterator<PlayerId> for SeatList {
    fn from_iter<I: IntoIterator<Item = PlayerId>>(players: I) -> Self {
        let mut list = Self::new();
        for player in players {
            list.push(player);
        }
        list
    }
}
impl Deref for SeatList {
    type Target = [PlayerId];
    #[inline]
    fn deref(&self) -> &[PlayerId] {
        &self.players[..usize::from(self.len)]
    }
}
impl fmt::Debug for SeatList {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        (**self).fmt(f)
    }
}
impl PartialEq for SeatList {
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}
impl Eq for SeatList {}
impl PartialEq<Vec<PlayerId>> for SeatList {
    fn eq(&self, other: &Vec<PlayerId>) -> bool {
        **self == **other
    }
}
impl Serialize for SeatList {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        (**self).serialize(serializer)
    }
}
impl<'de> Deserialize<'de> for SeatList {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let players = Vec::<PlayerId>::deserialize(deserializer)?;
        let fits = players.len() <= PlayerCount::MAX;
        let list: Self = players.iter().copied().take(PlayerCount::MAX).collect();
        if !fits || *list != *players {
            return Err(D::Error::custom("a list of players names each once"));
        }
        Ok(list)
    }
}
