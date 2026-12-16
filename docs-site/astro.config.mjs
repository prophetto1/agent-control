import starlight from '@astrojs/starlight';
import { defineConfig } from 'astro/config';

export default defineConfig({
  integrations: [
    starlight({
      title: 'Agent Control',
      favicon: '/favicon.svg',
      social: [
        { icon: 'github', label: 'GitHub', href: 'https://github.com/prophetto1/agent-control' },
      ],
      sidebar: [
        { label: 'Start here', items: [{ slug: 'docs' }, { slug: 'docs/windows-quickstart' }] },
        { label: 'Engineering', items: [{ autogenerate: { directory: 'docs/engineering' } }] },
        { label: 'Integrations', items: [{ autogenerate: { directory: 'docs/integrations' } }] },
      ],
      customCss: ['./src/styles/docs.css'],
    }),
  ],
});
