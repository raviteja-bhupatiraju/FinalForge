{-# LANGUAGE RankNTypes #-}

-- | The free monad: the cheapest way to get a 'Monad' from any 'Functor'.
--
-- Think of @Free f a@ as a program: either it is finished with an @a@ ('Pure'), or it is one
-- instruction of the language @f@ followed by the rest of the program ('Free').  The monad
-- instance is just "append to the end", which is what do-notation does.
module Free (Free (..), liftF, foldFree) where

data Free f a
  = Pure a
  | Free (f (Free f a))

instance Functor f => Functor (Free f) where
  fmap f (Pure a) = Pure (f a)
  fmap f (Free x) = Free (fmap (fmap f) x)

instance Functor f => Applicative (Free f) where
  pure = Pure
  Pure f <*> x = fmap f x
  Free g <*> x = Free (fmap (<*> x) g)

instance Functor f => Monad (Free f) where
  Pure a >>= f = f a
  Free x >>= f = Free (fmap (>>= f) x)

-- | One instruction as a program.
liftF :: Functor f => f a -> Free f a
liftF = Free . fmap Pure

-- | Interpret a program in any monad @m@, given how to run a single instruction.
foldFree :: Monad m => (forall x. f x -> m x) -> Free f a -> m a
foldFree _ (Pure a) = pure a
foldFree run (Free x) = run x >>= foldFree run
