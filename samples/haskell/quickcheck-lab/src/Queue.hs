-- | A first-in first-out queue made of two lists, the classic purely functional design:
-- push onto the back list (cheap), pop from the front list (cheap), and when the front is
-- empty, reverse the back list into it (rare, and paid for by the pushes).
module Queue (Queue, empty, push, pop, toList, size) where

data Queue a = Queue [a] [a]
  deriving (Show)

empty :: Queue a
empty = Queue [] []

push :: a -> Queue a -> Queue a
push x (Queue front back) = Queue front (x : back)

pop :: Queue a -> Maybe (a, Queue a)
pop (Queue [] []) = Nothing
pop (Queue (x : front) back) = Just (x, Queue front back)
pop (Queue [] back) = pop (Queue (reverse back) [])

-- | Oldest first.
toList :: Queue a -> [a]
toList (Queue front back) = front ++ reverse back

size :: Queue a -> Int
size (Queue front back) = length front + length back
