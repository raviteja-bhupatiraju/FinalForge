{-# LANGUAGE DataKinds #-}
{-# LANGUAGE GADTs #-}
{-# LANGUAGE KindSignatures #-}

-- | A matrix is a vector of vectors, and the types say how big it is, so multiplying
-- matrices whose sizes do not fit is impossible to write.
module Matrix
  ( Matrix
  , Row
  , transposeM
  , mulM
  , identity3
  , toLists
  ) where

import Vec

type Row n a = Vec n a

-- | @Matrix r c a@: r rows of c columns.
type Matrix (r :: Nat) (c :: Nat) a = Vec r (Vec c a)

-- | Transpose for a matrix with a known number of columns.  The 'SNat' says how many.
-- (We cannot recover it from the types alone at run time.)
transposeM :: SNat c -> Matrix r c a -> Matrix c r a
transposeM SZ _ = VNil
transposeM (SS c) rows = fmap vhead rows :> transposeM c (fmap vtail rows)

-- | (r x k) times (k x c) is (r x c).  Pass the number of columns of the right-hand side.
-- A mismatch of the inner sizes is a type error, not a run-time check.
mulM :: Num a => SNat c -> Matrix r k a -> Matrix k c a -> Matrix r c a
mulM c a b = fmap (\row -> fmap (dot row) cols) a
  where
    cols = transposeM c b
    dot x y = sum (vzipWith (*) x y)

identity3 :: Num a => Matrix ('S ('S ('S 'Z))) ('S ('S ('S 'Z))) a
identity3 =
  (1 :> 0 :> 0 :> VNil)
    :> (0 :> 1 :> 0 :> VNil)
    :> (0 :> 0 :> 1 :> VNil)
    :> VNil

toLists :: Matrix r c a -> [[a]]
toLists = vtoList . fmap vtoList
