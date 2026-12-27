import { FeaturesSection } from './components/FeaturesSection';
import { Footer } from './components/Footer';
import { HeroSection } from './components/HeroSection';
import { InteractivePlayerDemo } from './components/InteractivePlayerDemo';
import { Navbar } from './components/Navbar';
import { OpenSourceSection } from './components/OpenSourceSection';
import { ProjectsSection } from './components/ProjectsSection';
import { PlayerProvider } from './context/PlayerContext';
import { usePageTasteMotion } from './hooks/useTasteMotion';

export function App() {
  usePageTasteMotion();

  return (
    <PlayerProvider>
      <div className="min-h-screen bg-[#060608] text-[#F5F5F7]">
        <a
          href="#main-content"
          className="sr-only focus:not-sr-only focus:fixed focus:top-3 focus:left-3 focus:z-[100] focus:rounded-[8px] focus:bg-[#F5F5F7] focus:px-4 focus:py-2 focus:text-[13px] focus:font-medium focus:text-[#09090B]"
        >
          Skip to main content
        </a>

        <Navbar />

        <main id="main-content">
          <HeroSection />
          <InteractivePlayerDemo />
          <ProjectsSection />
          <FeaturesSection />
          <OpenSourceSection />
        </main>

        <Footer />
      </div>
    </PlayerProvider>
  );
}

export default App;
