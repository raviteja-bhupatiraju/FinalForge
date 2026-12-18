//! The Haskell project templates: the common set (Console Application, Library, Unit Test Project)
//! and the tasty package.  Every one is a cabal package that builds offline except those that name
//! hspec or tasty, which cabal downloads from Hackage the first time.

use std::path::{Path, PathBuf};

fn write(dir: &Path, rel: &str, text: &str, name: &str) -> std::io::Result<PathBuf> {
    let p = dir.join(rel);
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent)?;
    }
    if !p.exists() {
        std::fs::write(&p, text.replace("$NAME", name))?;
    }
    Ok(p)
}

const GITIGNORE: &str = "dist-newstyle/\n.stack-work/\nbin/\n*.o\n*.hi\n.ghc.environment.*\n";

const CABAL_COMMON: &str = "cabal-version:      2.4\nname:               $NAME\nversion:            0.1.0.0\nbuild-type:         Simple\n\ncommon shared\n    default-language: Haskell2010\n    ghc-options:      -Wall\n\n";

const GREETING: &str = r#"-- | The pure part of the program: easy to test, no input or output.
module Greeting
  ( greet
  , greetAll
  ) where

-- | A greeting for one name.
--
-- >>> greet "world"
-- "Hello, world!"
greet :: String -> String
greet name = "Hello, " ++ name ++ "!"

-- | Greetings for several names, or for the world when there are none.
greetAll :: [String] -> [String]
greetAll [] = [greet "world"]
greetAll names = map greet names
"#;

const MAIN: &str = r#"module Main (main) where

import Greeting (greetAll)
import System.Environment (getArgs)
import System.Exit (exitFailure)
import System.IO (hPutStrLn, stderr)

-- | Prints a greeting for each argument; @--fail@ exits with an error code.
main :: IO ()
main = do
  args <- getArgs
  case args of
    ["--fail"] -> hPutStrLn stderr "failing on request" >> exitFailure
    names -> mapM_ putStrLn (greetAll names)
"#;

const SPEC_PLAIN: &str = r#"module Main (main) where

import Control.Monad (unless)
import Greeting
import System.Exit (exitFailure)

-- | A check prints "name: OK" or "name: FAIL" (the Test Explorer reads this).
check :: String -> Bool -> IO Bool
check name ok = do
  putStrLn ("  " ++ name ++ ": " ++ (if ok then "OK" else "FAIL"))
  pure ok

main :: IO ()
main = do
  putStrLn "Greeting"
  results <-
    sequence
      [ check "greets a name" (greet "Ada" == "Hello, Ada!")
      , check "greets the world by default" (greetAll [] == ["Hello, world!"])
      , check "greets each name" (length (greetAll ["a", "b"]) == 2)
      ]
  unless (and results) exitFailure
"#;

const NUMBERS: &str = r#"-- | Small numeric helpers, documented with Haddock.
module Numbers
  ( average
  , clamp
  ) where

-- | The mean of a list, or 'Nothing' for an empty one.
--
-- >>> average [1, 2, 3, 4]
-- Just 2.5
average :: [Double] -> Maybe Double
average [] = Nothing
average xs = Just (sum xs / fromIntegral (length xs))

-- | Limits a value to a range.
--
-- >>> clamp (0, 10) 15
-- 10
clamp :: Ord a => (a, a) -> a -> a
clamp (lo, hi) = max lo . min hi
"#;

const SPEC_NUMBERS: &str = r#"module Main (main) where

import Control.Monad (unless)
import Numbers
import System.Exit (exitFailure)

check :: String -> Bool -> IO Bool
check name ok = do
  putStrLn ("  " ++ name ++ ": " ++ (if ok then "OK" else "FAIL"))
  pure ok

main :: IO ()
main = do
  putStrLn "Numbers"
  results <-
    sequence
      [ check "average of a list" (average [1, 2, 3, 4] == Just 2.5)
      , check "average of nothing" (average [] == Nothing)
      , check "clamp above" (clamp (0, 10 :: Int) 15 == 10)
      , check "clamp inside" (clamp (0, 10 :: Int) 5 == 5)
      ]
  unless (and results) exitFailure
"#;

const SPEC_HSPEC: &str = r#"module Main (main) where

import Calc
import Test.Hspec
import Test.QuickCheck

main :: IO ()
main = hspec $ do
  describe "Calc.add" $ do
    it "adds two numbers" $
      add 2 3 `shouldBe` 5
    it "is commutative" $
      property $ \a b -> add a b == add b (a :: Int)

  describe "Calc.safeDiv" $ do
    it "divides" $
      safeDiv 10 2 `shouldBe` Just 5
    it "refuses to divide by zero" $
      safeDiv 1 0 `shouldBe` Nothing
"#;

const CALC: &str = r#"-- | The code under test.
module Calc
  ( add
  , safeDiv
  ) where

add :: Int -> Int -> Int
add = (+)

-- | Division that cannot crash.
safeDiv :: Int -> Int -> Maybe Int
safeDiv _ 0 = Nothing
safeDiv a b = Just (a `div` b)
"#;

const SPEC_TASTY: &str = r#"module Main (main) where

import Calc
import Test.Tasty
import Test.Tasty.HUnit
import Test.Tasty.QuickCheck

main :: IO ()
main = defaultMain tests

tests :: TestTree
tests =
  testGroup
    "Calc"
    [ testGroup
        "unit tests"
        [ testCase "adds" $ add 2 3 @?= 5
        , testCase "divides" $ safeDiv 10 2 @?= Just 5
        , testCase "refuses to divide by zero" $ safeDiv 1 0 @?= Nothing
        ]
    , testGroup
        "properties"
        [ testProperty "addition is commutative" $ \a b -> add a b == add b (a :: Int)
        ]
    ]
"#;

/// Makes template `key` in `dir` for a package named `name`; returns the file to open.
pub fn create(key: &str, dir: &Path, name: &str) -> std::io::Result<PathBuf> {
    if key == "haskell_shared_library" {
        return super::haskell_shared::create(dir, name);
    }
    std::fs::create_dir_all(dir)?;
    write(dir, ".gitignore", GITIGNORE, name)?;
    if !key.contains("_sample_") {
        let readme = format!(
            "# $NAME\n\n{}\n\n## Build, run and test\n\n    cabal build\n    cabal run $NAME\n    cabal test\n\nIn Final Forge: F9 builds and runs, the Test Explorer runs the tests, and haskell-language-server (Tools > Check Dependencies installs it with ghcup) gives types, completion, hlint hints and refactorings.\n",
            match key {
                "haskell_console" => "A console program with a pure module and a test suite.",
                "haskell_library" => "A library with documented functions and a test suite.",
                "haskell_tests" => "A package of hspec tests.",
                _ => "A package with a library, an executable and tasty tests.",
            }
        );
        write(dir, "README.md", &readme, name)?;
    }
    let cabal = format!("{name}.cabal");
    let exe = |extra_deps: &str| {
        format!(
            "executable $NAME\n    import:           shared\n    main-is:          Main.hs\n    hs-source-dirs:   app\n    build-depends:    base >=4.14 && <5, $NAME{extra_deps}\n"
        )
    };
    match key {
        "haskell_console" => {
            let text = format!(
                "{CABAL_COMMON}library\n    import:           shared\n    exposed-modules:  Greeting\n    hs-source-dirs:   src\n    build-depends:    base >=4.14 && <5\n\n{}\ntest-suite $NAME-test\n    import:           shared\n    type:             exitcode-stdio-1.0\n    main-is:          Spec.hs\n    hs-source-dirs:   test\n    build-depends:    base >=4.14 && <5, $NAME\n",
                exe("")
            );
            write(dir, &cabal, &text, name)?;
            write(dir, "src/Greeting.hs", GREETING, name)?;
            write(dir, "test/Spec.hs", SPEC_PLAIN, name)?;
            write(dir, "app/Main.hs", MAIN, name)
        }
        "haskell_library" => {
            let text = format!(
                "{CABAL_COMMON}library\n    import:           shared\n    exposed-modules:  Numbers\n    hs-source-dirs:   src\n    build-depends:    base >=4.14 && <5\n\ntest-suite $NAME-test\n    import:           shared\n    type:             exitcode-stdio-1.0\n    main-is:          Spec.hs\n    hs-source-dirs:   test\n    build-depends:    base >=4.14 && <5, $NAME\n"
            );
            write(dir, &cabal, &text, name)?;
            write(dir, "test/Spec.hs", SPEC_NUMBERS, name)?;
            write(dir, "src/Numbers.hs", NUMBERS, name)
        }
        "haskell_tests" => {
            let text = format!(
                "{CABAL_COMMON}library\n    import:           shared\n    exposed-modules:  Calc\n    hs-source-dirs:   src\n    build-depends:    base >=4.14 && <5\n\ntest-suite $NAME-test\n    import:           shared\n    type:             exitcode-stdio-1.0\n    main-is:          Spec.hs\n    hs-source-dirs:   test\n    build-depends:    base >=4.14 && <5, $NAME, hspec, QuickCheck\n"
            );
            write(dir, &cabal, &text, name)?;
            write(dir, "src/Calc.hs", CALC, name)?;
            write(dir, "test/Spec.hs", SPEC_HSPEC, name)
        }
        "haskell_tasty" => {
            let text = format!(
                "{CABAL_COMMON}library\n    import:           shared\n    exposed-modules:  Calc\n    hs-source-dirs:   src\n    build-depends:    base >=4.14 && <5\n\n{}\ntest-suite $NAME-test\n    import:           shared\n    type:             exitcode-stdio-1.0\n    main-is:          Spec.hs\n    hs-source-dirs:   test\n    build-depends:    base >=4.14 && <5, $NAME, tasty, tasty-hunit, tasty-quickcheck\n",
                exe("")
            );
            write(dir, &cabal, &text, name)?;
            write(dir, "src/Calc.hs", CALC, name)?;
            write(dir, "test/Spec.hs", SPEC_TASTY, name)?;
            write(
                dir,
                "app/Main.hs",
                "module Main (main) where\n\nimport Calc (add)\n\nmain :: IO ()\nmain = print (add 2 3)\n",
                name,
            )
        }
        k => super::haskell_samples::create(k, dir),
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn every_template_makes_a_cabal_package() {
        crate::register();
        use crate::lang::Language;
        for t in crate::lang::haskell::Haskell.templates() {
            let dir =
                std::env::temp_dir().join(format!("rs-hs-tpl-{}-{}", std::process::id(), t.key));
            let _ = std::fs::remove_dir_all(&dir);
            let open = crate::lang::haskell::Haskell
                .create_from_template(t.key, &dir)
                .unwrap();
            assert!(open.is_file(), "{}", t.key);
            assert!(crate::lang::haskell::Haskell.is_project(&dir), "{}", t.key);
            let pkgs = crate::lang::haskell::packages(&dir);
            assert!(
                !pkgs.is_empty() && !pkgs[0].1.components.is_empty(),
                "{}",
                t.key
            );
            if t.runs {
                assert!(
                    crate::lang::haskell::main_executable(&dir).is_some(),
                    "{} runs",
                    t.key
                );
            }
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn the_console_template_names_the_package_after_the_folder() {
        crate::register();
        let dir = std::env::temp_dir()
            .join(format!("rs-hs-name-{}", std::process::id()))
            .join("My App");
        let _ = std::fs::remove_dir_all(&dir);
        let name = crate::lang::haskell::package_name_for(&dir);
        assert_eq!(name, "my-app");
        crate::lang::haskell_templates::create("haskell_console", &dir, &name).unwrap();
        let text = std::fs::read_to_string(dir.join("my-app.cabal")).unwrap();
        assert!(text.contains("name:               my-app") && text.contains("executable my-app"));
        let _ = std::fs::remove_dir_all(dir.parent().unwrap());
    }
}
