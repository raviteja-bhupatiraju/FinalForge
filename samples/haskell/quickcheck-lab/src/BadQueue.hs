-- | The same queue with ONE small bug, planted on purpose.  Can you spot it by reading?
-- Most people cannot; a property test finds it in a fraction of a second.  Run the program
-- (or the tests) and see what QuickCheck reports.
module BadQueue (Queue, empty, push, pop, toList, size) where

data Queue a = Queue [a] [a]
  deriving (Show)

empty :: Queue a
empty = Queue [] []

push :: a -> Queue a -> Queue a
push x (Queue front back) = Queue front (x : back)

pop :: Queue a -> Maybe (a, Queue a)
pop (Queue [] []) = Nothing
pop (Queue (x : front) back) = Just (x, Queue front back)
pop (Queue [] back)
  | length back > 2 = pop (Queue back []) -- BUG: forgot 'reverse' for longer queues
  | otherwise = pop (Queue (reverse back) [])

toList :: Queue a -> [a]
toList (Queue front back) = front ++ reverse back

size :: Queue a -> Int
size (Queue front back) = length front + length back
