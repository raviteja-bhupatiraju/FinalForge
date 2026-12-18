{-# LANGUAGE DataKinds #-}
{-# LANGUAGE EmptyCase #-}
{-# LANGUAGE GADTs #-}
{-# LANGUAGE KindSignatures #-}
{-# LANGUAGE StandaloneDeriving #-}
{-# LANGUAGE TypeFamilies #-}
{-# LANGUAGE TypeOperators #-}

-- | Vectors whose length is part of their type.
--
-- Ordinary lists make you ask at run time "is it empty?".  Here the question is answered
-- by the compiler:
--
-- > vhead (1 :> 2 :> VNil)   -- fine
-- > vhead VNil              -- does not compile: VNil has length Z (zero), vhead wants S n
--
-- Three features work together:
--
--   * DataKinds: promote the constructors of 'Nat' to the type level, so @'Z@ and @'S n@ are types;
--   * GADTs:     each constructor of 'Vec' says what length it produces;
--   * TypeFamilies: 'Plus' is a function on those types, evaluated by the compiler.
module Vec
  ( Nat (..)
  , Vec (..)
  , SNat (..)
  , Fin (..)
  , Plus
  , vhead
  , vtail
  , vzip
  , vzipWith
  , vappend
  , vreplicate
  , vtoList
  , vindex
  , SomeVec (..)
  , fromList
  , vlength
  ) where

-- | Numbers, as data.  With DataKinds, @'Z@ and @'S@ also exist as types.
data Nat = Z | S Nat

-- | @Vec n a@ holds exactly @n@ values of type @a@.
data Vec (n :: Nat) a where
  VNil :: Vec 'Z a
  (:>) :: a -> Vec n a -> Vec ('S n) a

infixr 5 :>

deriving instance Show a => Show (Vec n a)

instance Eq a => Eq (Vec n a) where
  VNil == VNil = True
  (x :> xs) == (y :> ys) = x == y && xs == ys

instance Functor (Vec n) where
  fmap _ VNil = VNil
  fmap f (x :> xs) = f x :> fmap f xs

instance Foldable (Vec n) where
  foldr _ z VNil = z
  foldr f z (x :> xs) = f x (foldr f z xs)

-- | Only vectors of length at least 1 are accepted.  No @Maybe@, no exception.
vhead :: Vec ('S n) a -> a
vhead (x :> _) = x

-- | The tail of a vector of length n+1 has length n.
vtail :: Vec ('S n) a -> Vec n a
vtail (_ :> xs) = xs

-- | Both arguments have the same @n@: no truncation and no error case, and the compiler
-- knows it, so GHC does not even ask for the @VNil@/@:>@ mixed cases.
vzip :: Vec n a -> Vec n b -> Vec n (a, b)
vzip = vzipWith (,)

vzipWith :: (a -> b -> c) -> Vec n a -> Vec n b -> Vec n c
vzipWith _ VNil VNil = VNil
vzipWith f (x :> xs) (y :> ys) = f x y :> vzipWith f xs ys

-- | A type-level function: adding natural numbers.  The compiler runs it while it type checks.
type family Plus (m :: Nat) (n :: Nat) :: Nat where
  Plus 'Z n = n
  Plus ('S m) n = 'S (Plus m n)

-- | The result has length @m + n@; the compiler checks our recursion really produces that.
vappend :: Vec m a -> Vec n a -> Vec (Plus m n) a
vappend VNil ys = ys
vappend (x :> xs) ys = x :> vappend xs ys

-- | A number you can ask for at run time and that is also known to the type checker.
data SNat (n :: Nat) where
  SZ :: SNat 'Z
  SS :: SNat n -> SNat ('S n)

-- | To build a vector of length @n@ we need the length as a value: that is what 'SNat' is.
vreplicate :: SNat n -> a -> Vec n a
vreplicate SZ _ = VNil
vreplicate (SS n) x = x :> vreplicate n x

vtoList :: Vec n a -> [a]
vtoList = foldr (:) []

vlength :: Vec n a -> Int
vlength = length

-- | A position inside a vector of length @n@: the type @Fin n@ has exactly @n@ values.
data Fin (n :: Nat) where
  FZ :: Fin ('S n)
  FS :: Fin n -> Fin ('S n)

-- | Indexing that cannot go out of bounds.
vindex :: Vec n a -> Fin n -> a
vindex (x :> _) FZ = x
vindex (_ :> xs) (FS i) = vindex xs i
vindex VNil i = case i of {} -- no value of type Fin Z exists

-- | A vector whose length is only known at run time (e.g. from a file).
-- The length is hidden in the type, together with a proof ('SNat') of what it was.
data SomeVec a where
  SomeVec :: SNat n -> Vec n a -> SomeVec a

-- | Convert a list; the length is discovered while building.
fromList :: [a] -> SomeVec a
fromList [] = SomeVec SZ VNil
fromList (x : xs) = case fromList xs of
  SomeVec n v -> SomeVec (SS n) (x :> v)
