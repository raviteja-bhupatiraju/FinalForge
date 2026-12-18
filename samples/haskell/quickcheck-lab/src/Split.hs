-- | Splitting a bill in whole cents: nobody may pay a fraction of a cent, nothing may be lost,
-- and the shares must be as even as possible.
module Split (splitBill) where

-- | @splitBill people cents@: the first few people pay one cent more when it does not divide evenly.
splitBill :: Int -> Int -> [Int]
splitBill people cents = [base + (if i < extra then 1 else 0) | i <- [0 .. people - 1]]
  where
    (base, extra) = cents `divMod` people
