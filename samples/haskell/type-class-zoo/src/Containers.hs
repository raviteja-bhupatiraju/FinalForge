{-# LANGUAGE DeriveFunctor #-}

-- | Instances you write yourself: 'Functor', 'Foldable', 'Traversable', 'Semigroup' and 'Monoid'.
--
-- Once a tree is 'Foldable', @sum@, @length@, @elem@, @maximum@, @toList@ and @foldMap@
-- all work on it without being written again.
module Containers
  ( Tree (..)
  , fromList
  , insert
  , Stats (..)
  , stat
  , Pair (..)
  , Rose (..)
  ) where

-- | A binary search tree.
data Tree a = Leaf | Node (Tree a) a (Tree a)
  deriving (Show, Eq)

insert :: Ord a => a -> Tree a -> Tree a
insert x Leaf = Node Leaf x Leaf
insert x t@(Node l v r) = case compare x v of
  LT -> Node (insert x l) v r
  GT -> Node l v (insert x r)
  EQ -> t

fromList :: Ord a => [a] -> Tree a
fromList = foldr insert Leaf

-- | Functor: apply a function to every element, keep the shape.
instance Functor Tree where
  fmap _ Leaf = Leaf
  fmap f (Node l v r) = Node (fmap f l) (f v) (fmap f r)

-- | Foldable: say how to fold once (here in sorted, left to right order).
instance Foldable Tree where
  foldr _ z Leaf = z
  foldr f z (Node l v r) = foldr f (f v (foldr f z r)) l

-- | Traversable: map with effects, keeping the shape.  The effect can be 'Maybe'
-- (all or nothing), 'Either' (first error), lists (all combinations), 'IO', ...
instance Traversable Tree where
  traverse _ Leaf = pure Leaf
  traverse f (Node l v r) = Node <$> traverse f l <*> f v <*> traverse f r

-- | Summary of numbers.  A 'Monoid' is a way to combine values that has an "empty" value
-- and does not care about grouping, so a fold can be split across anything (even threads).
data Stats = Stats {count :: Int, total :: Int, smallest :: Maybe Int, biggest :: Maybe Int}
  deriving (Show, Eq)

instance Semigroup Stats where
  Stats c1 t1 s1 b1 <> Stats c2 t2 s2 b2 =
    Stats (c1 + c2) (t1 + t2) (pick min s1 s2) (pick max b1 b2)
    where
      pick f (Just a) (Just b) = Just (f a b)
      pick _ a Nothing = a
      pick _ Nothing b = b

instance Monoid Stats where
  mempty = Stats 0 0 Nothing Nothing

-- | The statistics of one number.  @foldMap stat tree@ is then the statistics of the whole tree.
stat :: Int -> Stats
stat n = Stats 1 n (Just n) (Just n)

-- | Deriving a Functor works too (needs the DeriveFunctor extension).  Compare with the
-- hand-written instance for 'Tree': the compiler produces the same thing.
data Pair a = Pair a a
  deriving (Show, Eq, Functor)

-- | A tree with any number of children, and an instance that does not repeat the
-- recursion by hand: the children are a list, which is already 'Foldable'.
data Rose a = Rose a [Rose a]
  deriving (Show, Eq, Functor)

instance Foldable Rose where
  foldMap f (Rose a kids) = f a <> foldMap (foldMap f) kids
