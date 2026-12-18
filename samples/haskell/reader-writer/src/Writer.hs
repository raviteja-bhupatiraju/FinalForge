-- | A computation that produces a result and, on the side, a log.
-- The log can be any 'Monoid': a list of messages, a sum, a set, ...
--
-- > Writer w a  ==  (a, w)
--
-- The monad instance appends the logs of consecutive steps with '<>'.  Nothing is
-- printed and nothing is mutated; the log is just a second result that is combined for you.
module Writer (Writer (..), tell, execWriter) where

newtype Writer w a = Writer {runWriter :: (a, w)}

instance Functor (Writer w) where
  fmap f (Writer (a, w)) = Writer (f a, w)

instance Monoid w => Applicative (Writer w) where
  pure a = Writer (a, mempty)
  Writer (f, w1) <*> Writer (a, w2) = Writer (f a, w1 <> w2)

instance Monoid w => Monad (Writer w) where
  Writer (a, w1) >>= f =
    let Writer (b, w2) = f a
     in Writer (b, w1 <> w2)

-- | Add to the log.
tell :: w -> Writer w ()
tell w = Writer ((), w)

-- | Only the log.
execWriter :: Writer w a -> w
execWriter = snd . runWriter
