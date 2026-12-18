{-# LANGUAGE RankNTypes #-}

-- | Lenses from scratch, in the van Laarhoven style used by the `lens` and `optics` packages.
--
-- Updating a field of a field of a field is the thing records are bad at:
--
-- > company { depots = map (\d -> d { manager = (manager d) { age = age (manager d) + 1 } }) (depots company) }
--
-- A lens is a first-class "path" to a part.  It has ONE type, and from it you get reading,
-- writing and modifying; paths compose with the ordinary function composition (.).
--
-- The trick: a lens is a function  @(a -> f a) -> s -> f s@  for ANY functor @f@.
--
--   * choose @f = Identity@ and you get "modify";
--   * choose @f = Const a@  and you get "read";
--   * choose @f = Const [a]@ with an Applicative and you get "read all" (traversals).
module Lens
  ( Lens
  , Traversal
  , lens
  , view
  , over
  , set
  , toListOf
  , sumOf
  , preview
  , (^.)
  , (.~)
  , (%~)
  , (^..)
  , (&)
  , _1
  , _2
  , traversed
  , both
  , ix
  , at
  , Prism' (..)
  , prismT
  , _Just'
  , _Left'
  ) where

import Data.Function ((&))
import Data.Functor.Const (Const (..))
import Data.Functor.Identity (Identity (..))
import qualified Data.Map as Map
import Data.Monoid (First (..), Sum (..))

-- | Focus on exactly one @a@ inside an @s@.
type Lens s a = forall f. Functor f => (a -> f a) -> s -> f s

-- | Focus on zero or more @a@ inside an @s@.  Every 'Lens' is a 'Traversal'.
type Traversal s a = forall f. Applicative f => (a -> f a) -> s -> f s

-- | Make a lens from a getter and a setter.
lens :: (s -> a) -> (s -> a -> s) -> Lens s a
lens getter setter f s = setter s <$> f (getter s)

-- | Read the focus.  With @Const@, "fmap" ignores the function and keeps the value.
view :: ((a -> Const a a) -> s -> Const a s) -> s -> a
view l = getConst . l Const

-- | Change every focus.  With @Identity@, "fmap" is just function application.
over :: ((a -> Identity a) -> s -> Identity s) -> (a -> a) -> s -> s
over l f = runIdentity . l (Identity . f)

set :: ((a -> Identity a) -> s -> Identity s) -> a -> s -> s
set l a = over l (const a)

-- | All foci, in order.
toListOf :: ((a -> Const [a] a) -> s -> Const [a] s) -> s -> [a]
toListOf l = getConst . l (\a -> Const [a])

sumOf :: Num a => ((a -> Const (Sum a) a) -> s -> Const (Sum a) s) -> s -> a
sumOf l = getSum . getConst . l (Const . Sum)

-- | The first focus, if there is one.
preview :: ((a -> Const (First a) a) -> s -> Const (First a) s) -> s -> Maybe a
preview l = getFirst . getConst . l (Const . First . Just)

infixl 8 ^.
infixl 8 ^..
infixr 4 .~
infixr 4 %~

(^.) :: s -> ((a -> Const a a) -> s -> Const a s) -> a
s ^. l = view l s

(^..) :: s -> ((a -> Const [a] a) -> s -> Const [a] s) -> [a]
s ^.. l = toListOf l s

(.~) :: ((a -> Identity a) -> s -> Identity s) -> a -> s -> s
(.~) = set

(%~) :: ((a -> Identity a) -> s -> Identity s) -> (a -> a) -> s -> s
(%~) = over

-- Ready-made optics.

_1 :: Lens (a, b) a
_1 f (a, b) = (\a' -> (a', b)) <$> f a

_2 :: Lens (a, b) b
_2 f (a, b) = (\b' -> (a, b')) <$> f b

-- | Every element of any container ('Traversable' is exactly "has a traversal").
traversed :: Traversable t => Traversal (t a) a
traversed = traverse

-- | Both parts of a pair of the same type.
both :: Traversal (a, a) a
both f (a, b) = (,) <$> f a <*> f b

-- | The value at a key, if the key is present (a traversal with zero or one focus).
ix :: Ord k => k -> Traversal (Map.Map k v) v
ix k f m = case Map.lookup k m of
  Nothing -> pure m
  Just v -> (\v' -> Map.insert k v' m) <$> f v

-- | The slot for a key, present or not; setting 'Nothing' removes it.
at :: Ord k => k -> Lens (Map.Map k v) (Maybe v)
at k f m = (\r -> maybe (Map.delete k m) (\v -> Map.insert k v m) r) <$> f (Map.lookup k m)

-- | A prism, kept simple: a partial getter and a way to build.  It focuses on one
-- constructor of a sum type.  (The real library makes this composable with (.) too, using
-- more machinery: see "Try this" in the README.)
data Prism' s a = Prism' {match :: s -> Maybe a, build :: a -> s}

-- | A prism viewed as a 'Traversal': zero foci when the constructor does not match.
prismT :: Prism' s a -> Traversal s a
prismT (Prism' m b) f s = maybe (pure s) (fmap b . f) (m s)

_Just' :: Prism' (Maybe a) a
_Just' = Prism' id Just

_Left' :: Prism' (Either a b) a
_Left' = Prism' (either Just (const Nothing)) Left
