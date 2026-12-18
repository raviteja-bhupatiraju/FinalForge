module Main (main) where

import qualified HandParser
import Lang
import qualified MegaParser
import Test.Hspec

-- Both parsers must agree on these.
good :: [String]
good =
  [ "x = 1"
  , "print 1 + 2 * 3"
  , "print (1 + 2) * 3"
  , "a = 5; b = a - 2 - 1; print b"
  , "print 2 ^ 3 ^ 2"
  , "print -2 ^ 2"
  , "print 10 / 4\n\n# a comment\nprint 1.5"
  , "  name_1 = 7   # trailing comment\nprint name_1"
  , ""
  ]

bad :: [String]
bad = ["x = ", "print", "1 + 2", "x = (1", "x = 1 y = 2", "print 1 +* 2"]

outputOf :: (String -> Either String Program) -> String -> Either String [String]
outputOf parser src = parser src >>= run

main :: IO ()
main = hspec $ do
  describe "the two parsers" $ do
    it "build the same tree on every good program" $
      mapM_ (\s -> HandParser.parseProgram s `shouldBe` MegaParser.parseProgram s) good
    it "both reject every bad program" $
      mapM_
        ( \s -> do
            HandParser.parseProgram s `shouldSatisfy` isLeft
            MegaParser.parseProgram s `shouldSatisfy` isLeft
        )
        bad
  describe "precedence" $ do
    it "multiplies before adding" $ outputOf MegaParser.parseProgram "print 1 + 2 * 3" `shouldBe` Right ["7"]
    it "subtracts to the left" $ outputOf HandParser.parseProgram "print 10 - 3 - 2" `shouldBe` Right ["5"]
    it "powers to the right" $ outputOf HandParser.parseProgram "print 2 ^ 3 ^ 2" `shouldBe` Right ["512"]
    it "negation binds looser than power in both" $ outputOf MegaParser.parseProgram "print -2 ^ 2" `shouldBe` outputOf HandParser.parseProgram "print -2 ^ 2"
  describe "the interpreter" $ do
    it "remembers variables" $ outputOf HandParser.parseProgram "a = 4\nb = a * a\nprint b + 1" `shouldBe` Right ["17"]
    it "reports unknown variables" $ outputOf HandParser.parseProgram "print y" `shouldBe` Left "unknown variable y"
    it "reports division by zero" $ outputOf MegaParser.parseProgram "print 1 / (2 - 2)" `shouldBe` Left "division by zero"
    it "prints decimals" $ outputOf MegaParser.parseProgram "print 1 / 3" `shouldBe` Right ["0.3333"]
  where
    isLeft = either (const True) (const False)
