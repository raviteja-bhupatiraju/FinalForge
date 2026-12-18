-- | A computation that can read a shared value (a "configuration") but never
-- change it.  It is nothing more than a function from that value:
--
-- > Reader r a  ==  r -> a
--
-- The monad instance passes the same @r@ to every step, so you stop threading it
-- through every function signature by hand.
module Reader (Reader (..), ask, asks, local) where

newtype Reader r a = Reader {runReader :: r -> a}

instance Functor (Reader r) where
  fmap f (Reader g) = Reader (f . g)

instance Applicative (Reader r) where
  pure a = Reader (const a)
  Reader f <*> Reader g = Reader (\r -> f r (g r))

instance Monad (Reader r) where
  -- Run the first computation with r, feed its answer to f, run the result with the same r.
  Reader g >>= f = Reader (\r -> runReader (f (g r)) r)

-- | The whole environment.
ask :: Reader r r
ask = Reader id

-- | One part of it.
asks :: (r -> a) -> Reader r a
asks = Reader

-- | Run a computation in a modified environment; the change is invisible outside it.
local :: (r -> r) -> Reader r a -> Reader r a
local change (Reader g) = Reader (g . change)
