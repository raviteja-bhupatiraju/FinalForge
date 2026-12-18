-- | The program and its forms (the project file, Delphi's .dpr), made by Final Forge.  It keeps the
-- lists between its @rust-studio:@ lines; the rest is yours.
module Main (main) where

import Ccl (run, withApp)
-- rust-studio: modules
import qualified Unit1Wire as Unit1
-- rust-studio: end of modules

-- | Only the classes the forms use are registered, and so linked in.  'withApp' makes the app on the
-- main thread (the one that runs the message loop) and frees it at the end.
main :: IO ()
main = withApp $ \app -> do
  -- rust-studio: units
  Unit1.registerClasses app
  -- rust-studio: forms (created at start-up; the first form is the main form)
  _ <- Unit1.create app
  -- rust-studio: end
  run app
