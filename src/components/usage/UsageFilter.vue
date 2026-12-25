<template>
  <el-form inline class="usage-filter" @submit.prevent="emit('query')">
    <el-form-item class="account-filter">
      <el-input v-model="filters.account_name" placeholder="账号名称" clearable />
    </el-form-item>
    <el-form-item class="model-filter">
      <el-input v-model="filters.model" placeholder="模型" clearable />
    </el-form-item>
    <el-form-item class="select-filter">
      <el-select v-model="filters.kind" placeholder="全部类型" clearable>
        <el-option label="OpenAI" value="openai" />
        <el-option label="Anthropic" value="anthropic" />
      </el-select>
    </el-form-item>
    <el-form-item label="推理强度" class="effort-filter">
      <el-select v-model="filters.reasoning_effort" aria-label="推理强度筛选">
        <el-option label="非空（有推理强度）" value="__nonempty__" />
        <el-option label="全部" value="" />
        <el-option
          v-for="effort in reasoningEfforts"
          :key="effort"
          :label="effort"
          :value="effort"
        />
      </el-select>
    </el-form-item>
    <el-form-item class="select-filter">
      <el-select v-model="filters.success" placeholder="全部结果" clearable>
        <el-option label="成功" :value="true" />
        <el-option label="失败" :value="false" />
      </el-select>
    </el-form-item>
    <el-form-item class="date-filter">
      <el-date-picker
        v-model="filters.started_after"
        type="date"
        value-format="YYYY-MM-DD"
        placeholder="开始日期"
        clearable
      />
    </el-form-item>
    <el-form-item class="date-filter">
      <el-date-picker
        v-model="filters.started_before"
        type="date"
        value-format="YYYY-MM-DD"
        placeholder="结束日期"
        clearable
      />
    </el-form-item>
    <el-form-item>
      <el-button type="primary" native-type="submit">查询</el-button>
    </el-form-item>
  </el-form>
</template>

<script setup lang="ts">
import type { UsageFilterState } from '../../api/usage';

const reasoningEfforts = ['none', 'minimal', 'low', 'medium', 'high', 'xhigh', 'max'];

const filters = defineModel<UsageFilterState>({ required: true });
const emit = defineEmits<{ query: [] }>();
</script>

<style scoped>
.usage-filter {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 0 8px;
  margin-bottom: 10px;
}

.usage-filter :deep(.el-form-item) {
  min-width: 0;
  margin-right: 0;
  margin-bottom: 10px;
}

.usage-filter :deep(.el-form-item__content) {
  min-width: 0;
}

.usage-filter :deep(.el-input),
.usage-filter :deep(.el-select),
.usage-filter :deep(.el-date-editor.el-input) {
  width: 100%;
}

.account-filter {
  flex: 2 1 150px;
  max-width: 260px;
}

.model-filter {
  flex: 2 1 110px;
  max-width: 220px;
}

.select-filter {
  flex: 1 1 116px;
  max-width: 150px;
}

.effort-filter {
  flex: 1 1 208px;
  max-width: 250px;
}

.date-filter {
  flex: 1 1 152px;
  max-width: 180px;
}
</style>
