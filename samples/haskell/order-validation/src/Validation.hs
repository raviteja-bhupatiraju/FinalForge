-- | Like 'Either', but its 'Applicative' instance keeps going after an error and
-- /collects/ all of them.
--
-- 'Either' cannot do this: its monad stops at the first 'Left', because the next step
-- may need the result of the previous one.  Independent checks (a name, an e-mail, ...)
-- do not need each other, and that independence is exactly what 'Applicative' expresses.
module Validation (Validation (..), fromEither, toEither) where

data Validation e a = Failure e | Success a
  deriving (Show, Eq)

instance Functor (Validation e) where
  fmap _ (Failure e) = Failure e
  fmap f (Success a) = Success (f a)

-- | Two failures: keep both.  This is why @e@ must be a 'Semigroup' (lists are).
instance Semigroup e => Applicative (Validation e) where
  pure = Success
  Failure e1 <*> Failure e2 = Failure (e1 <> e2)
  Failure e1 <*> Success _ = Failure e1
  Success _ <*> Failure e2 = Failure e2
  Success f <*> Success a = Success (f a)

-- | Lift a normal 'Either' check; its single error becomes a one-element list.
fromEither :: Either e a -> Validation [e] a
fromEither (Left e) = Failure [e]
fromEither (Right a) = Success a

toEither :: Validation e a -> Either e a
toEither (Failure e) = Left e
toEither (Success a) = Right a
