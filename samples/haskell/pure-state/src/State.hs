-- | A State monad in a dozen lines.
module State
  ( State
  , runState
  , evalState
  , get
  , put
  , modify
  , gets
  ) where

-- | A computation that reads and changes a state of type @s@ and gives an @a@.
newtype State s a = State {runState :: s -> (a, s)}

instance Functor (State s) where
  fmap f (State g) = State $ \s ->
    let (a, s') = g s
     in (f a, s')

instance Applicative (State s) where
  pure a = State $ \s -> (a, s)
  State f <*> State g = State $ \s ->
    let (h, s') = f s
        (a, s'') = g s'
     in (h a, s'')

instance Monad (State s) where
  -- | The whole idea: run the first step, hand its result and the new state to the next.
  State g >>= f = State $ \s ->
    let (a, s') = g s
     in runState (f a) s'

get :: State s s
get = State $ \s -> (s, s)

put :: s -> State s ()
put s = State $ \_ -> ((), s)

modify :: (s -> s) -> State s ()
modify f = State $ \s -> ((), f s)

gets :: (s -> a) -> State s a
gets f = fmap f get

evalState :: State s a -> s -> a
evalState m = fst . runState m
