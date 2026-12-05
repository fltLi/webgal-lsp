import { sveltekit } from '@sveltejs/kit/vite';
import { defineConfig } from 'vite';

export default defineConfig({
  plugins: [sveltekit()],
  // vitest 直接复用这份配置: 纯逻辑测试不需要额外的 test 块。
});
